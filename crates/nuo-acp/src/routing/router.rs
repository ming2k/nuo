use super::mailbox::{Mailbox, MailboxCore, MailboxHandle};
use crate::address::AgentAddress;
use crate::envelope::AgentEnvelope;
use crate::error::{ProtocolError, Result};
use crate::transport::TransportSender;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{RwLock, mpsc};

/// A gateway forwarding addresses with a given prefix to a remote host.
#[derive(Clone)]
struct RemoteGateway {
    prefix: String,
    sender: Arc<dyn TransportSender>,
    /// The enforcement a crossing must satisfy before the sender sees it.
    enforcement: super::BoundaryEnforcement,
}

/// How the router admits an envelope that is about to leave the process.
///
/// `[INV-ACP-02]`: an envelope crossing a process boundary is signed and
/// verified. The classification is **explicit** rather than a default, because a
/// defaulted value is exactly how `SignatureEnforcement::Permissive` came to
/// guard a boundary that shipped unsigned (`[INV-SEC-19]`).
#[derive(Clone)]
pub struct BoundaryEnforcement {
    /// `None` means the crossing is exempt; `Some(verifier)` means every envelope
    /// handed to a gateway must pass [`AgentEnvelope::enforce`] first.
    verifier: Option<Arc<dyn crate::signature::EnvelopeVerifier>>,
    /// The policy applied when a verifier is present.
    policy: crate::signature::SignatureEnforcement,
    /// The signer attached to outbound traffic, if this side signs.
    signer: Option<Arc<dyn crate::signature::EnvelopeSigner>>,
    /// Clock skew tolerated on an inbound timestamp.
    max_skew: Option<std::time::Duration>,
}

impl BoundaryEnforcement {
    /// **Crossing.** Every envelope handed to a gateway must carry a valid
    /// signature. This is the only constructor a production gateway should use.
    #[must_use]
    pub fn crossing(
        verifier: Arc<dyn crate::signature::EnvelopeVerifier>,
        signer: Option<Arc<dyn crate::signature::EnvelopeSigner>>,
    ) -> Self {
        Self {
            verifier: Some(verifier),
            policy: crate::signature::SignatureEnforcement::Strict,
            signer,
            // Five minutes: enough for ordinary clock drift between two hosts,
            // far short of a replay window worth attacking.
            max_skew: Some(std::time::Duration::from_secs(300)),
        }
    }

    /// **No crossing.** Same `Fabric`, same process. `[INV-ACP-02]` names the
    /// *process* boundary, not the agent boundary, so an in-process hand-off is
    /// legitimately exempt — and the exemption is this named value rather than an
    /// argument someone can leave out.
    ///
    /// Constructed only for a gateway whose sender is an in-process transport;
    /// `AgentRouter::route` is the only reader, and it never applies this to a
    /// local mailbox delivery (there is nothing to verify: the envelope never
    /// left).
    #[must_use]
    pub fn in_process() -> Self {
        Self {
            verifier: None,
            policy: crate::signature::SignatureEnforcement::Permissive,
            signer: None,
            max_skew: None,
        }
    }

    /// Whether this crossing verifies signatures at all.
    #[must_use]
    pub fn verifies(&self) -> bool {
        self.verifier.is_some()
    }
}

impl std::fmt::Debug for BoundaryEnforcement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BoundaryEnforcement")
            .field("verifies", &self.verifier.is_some())
            .field("policy", &self.policy)
            .field("signs", &self.signer.is_some())
            .finish()
    }
}

/// Message routing hub delivering envelopes between registered agent mailboxes
/// and forwarding remote-addressed traffic through attached gateways.
///
/// The router owns each mailbox's delivery core, so it can deliver correlated
/// replies and unsolicited traffic without holding the consuming receiver.
#[derive(Clone)]
pub struct AgentRouter {
    endpoints: Arc<RwLock<HashMap<AgentAddress, Arc<MailboxCore>>>>,
    gateways: Arc<RwLock<Vec<RemoteGateway>>>,
    policy: Arc<RwLock<Arc<dyn super::policy::RoutingPolicy>>>,
}

impl Default for AgentRouter {
    fn default() -> Self {
        Self {
            endpoints: Arc::new(RwLock::new(HashMap::new())),
            gateways: Arc::new(RwLock::new(Vec::new())),
            policy: Arc::new(RwLock::new(Arc::new(super::policy::AllowAllPolicy))),
        }
    }
}

impl AgentRouter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the dynamic routing policy for access control and topology supervision.
    pub async fn set_policy(&self, policy: Arc<dyn super::policy::RoutingPolicy>) {
        let mut guard = self.policy.write().await;
        *guard = policy;
    }

    /// Attaches a remote gateway: targets starting with `prefix` are forwarded
    /// to `sender` rather than resolved against local members. Longest prefix
    /// wins when several gateways overlap.
    /// Attach a gateway, declaring how it admits an envelope that leaves the
    /// process (`[INV-SEC-19]`).
    ///
    /// The `enforcement` parameter is required, not defaulted: the previous
    /// signature had no such concept at all, so every crossing shipped unsigned.
    pub async fn add_remote_gateway(
        &self,
        prefix: String,
        sender: Arc<dyn TransportSender>,
        enforcement: BoundaryEnforcement,
    ) {
        let mut guard = self.gateways.write().await;
        guard.retain(|g| g.prefix != prefix);
        guard.push(RemoteGateway {
            prefix,
            sender,
            enforcement,
        });
    }

    /// Detaches a previously attached gateway.
    pub async fn remove_remote_gateway(&self, prefix: &str) {
        let mut guard = self.gateways.write().await;
        guard.retain(|g| g.prefix != prefix);
    }

    /// Resolves the gateway responsible for `address`, if any.
    async fn gateway_for(&self, address: &AgentAddress) -> Option<RemoteGateway> {
        let guard = self.gateways.read().await;
        guard
            .iter()
            .filter(|g| address.as_str().starts_with(&g.prefix))
            .max_by_key(|g| g.prefix.len())
            .cloned()
    }

    /// Registers an agent address, returning its `Mailbox` for the serve loop.
    ///
    /// Outbound traffic from the mailbox is routed back through this router.
    pub async fn register(&self, address: AgentAddress, buffer: usize) -> Mailbox {
        let (outbound_tx, mut outbound_rx) = mpsc::channel::<AgentEnvelope>(buffer);
        let (mailbox, core) = Mailbox::new(buffer, outbound_tx);

        {
            let mut guard = self.endpoints.write().await;
            guard.insert(address.clone(), core);
        }

        // Forward outbound traffic from this mailbox into the routing network.
        let router = self.clone();
        tokio::spawn(async move {
            while let Some(env) = outbound_rx.recv().await {
                if let Err(err) = router.route(env).await {
                    tracing::warn!(error = %err, "router failed to deliver envelope");
                }
            }
        });

        mailbox
    }

    /// Unregisters an agent from the router.
    pub async fn unregister(&self, address: &AgentAddress) {
        let mut guard = self.endpoints.write().await;
        guard.remove(address);
    }

    /// Whether an address is currently registered locally.
    pub async fn is_registered(&self, address: &AgentAddress) -> bool {
        self.endpoints.read().await.contains_key(address)
    }

    /// Retrieves the delivery core for a registered address.
    pub async fn endpoint_for(&self, address: &AgentAddress) -> Option<Arc<MailboxCore>> {
        let guard = self.endpoints.read().await;
        guard.get(address).cloned()
    }

    /// Obtains a sending mailbox handle for a registered address.
    pub async fn mailbox_handle(&self, address: &AgentAddress) -> Option<MailboxHandle> {
        let core = self.endpoint_for(address).await?;
        Some(core.handle())
    }

    /// All locally registered addresses.
    pub async fn registered_addresses(&self) -> Vec<AgentAddress> {
        self.endpoints.read().await.keys().cloned().collect()
    }

    /// Routes an incoming envelope to its addressee.
    ///
    /// Local members take precedence; otherwise a matching gateway forwards the
    /// envelope off-host. Unroutable envelopes produce an explicit error rather
    /// than being silently dropped.
    ///
    /// Channel traffic does not appear here. A publication is recorded in its
    /// channel's log and the room points subscribers at it, so fan-out is
    /// resolved where subscriptions live rather than by the router.
    pub async fn route(&self, envelope: AgentEnvelope) -> Result<()> {
        let decision = {
            let guard = self.policy.read().await;
            guard.evaluate(&envelope)
        };
        if let super::policy::RoutingDecision::Deny { reason } = decision {
            return Err(ProtocolError::PolicyDenied(reason));
        }

        let endpoints: Vec<(AgentAddress, Arc<MailboxCore>)> = {
            let guard = self.endpoints.read().await;
            guard.iter().map(|(a, c)| (a.clone(), c.clone())).collect()
        };

        let target_addr = &envelope.target;

        if let Some((_, core)) = endpoints.iter().find(|(addr, _)| addr == target_addr) {
            return core.deliver(envelope).await;
        }

        if let Some(gateway) = self.gateway_for(target_addr).await {
            return self.cross(envelope, &gateway).await;
        }

        Err(ProtocolError::Unreachable(format!(
            "agent `{target_addr}` is neither a local member nor covered by a remote gateway"
        )))
    }

    /// Hand one envelope to a gateway, applying its declared boundary policy.
    ///
    /// This is the workspace's **one** envelope-admission site
    /// (`[INV-ACP-02]`, `[INV-SEC-20]`). It is a separate function rather than
    /// four lines inside `route` so the policy cannot be skipped by a future
    /// delivery path: `route` has exactly two exits that reach a sender, a local
    /// mailbox and this, and only one of them leaves the process.
    async fn cross(&self, mut envelope: AgentEnvelope, gateway: &RemoteGateway) -> Result<()> {
        let enforcement = &gateway.enforcement;
        if enforcement.verifies() {
            // Sign what we send when this side holds a key. An unsigned outbound
            // envelope reaching a strict peer would be rejected there, so signing
            // is the difference between a working bridge and one that fails at
            // the far end.
            if let Some(signer) = enforcement.signer.as_deref() {
                envelope.sign_with(signer).await?;
            }
            // Verify what we *are about to* send. This looks redundant and is
            // not: it catches the case where this side has a signer but the far
            // side's key is unknown, which would otherwise surface as a silent
            // drop on the peer instead of a named error here.
            envelope
                .enforce(
                    enforcement.verifier.as_deref(),
                    enforcement.policy,
                    enforcement.max_skew,
                )
                .await
                .map_err(ProtocolError::AdmissionRejected)?;
        }
        gateway.sender.send(envelope).await
    }
}
