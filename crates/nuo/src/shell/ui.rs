//! Application component composition. Structural behavior belongs to the
//! engine runtime; this module supplies typed identities and surface policy.
use graticule::Rect;
use graticule::ui::{Component, InputPolicy, LayoutBox, PointerPolicy, Scene, UiRuntime};

use crate::shell::sheet::SheetKind;
use crate::shell::surfaces::{DialogKind, OverlaySurface, SheetKind as SurfaceSheetKind};
use nuo_view::model::layout::{LayoutMap, PermissionActionHit, QuestionOptionHit};

/// Keyboard event families. Scene components claim the
/// families they own at mount time; keyboard routing resolves the foreground
/// per family, so an unclaimed family falls through to the components below.
pub mod family {
    /// Composer text editing: printable keys, caret motion, readline chords.
    pub const COMPOSER: u64 = 1 << 0;
    /// Transcript scrolling and step navigation.
    pub const TRANSCRIPT: u64 = 1 << 1;
    /// Sheet decision keys.
    pub const SHEET: u64 = 1 << 2;
    /// Completion-menu cycling and auto-accept.
    pub const COMPLETION: u64 = 1 << 3;
}

/// Non-overlapping hit-test layer bands (`[INV-SURFACE-11]`, `[INV-SURFACE-15]`,
/// ADR-0288, ADR-0294).
///
/// An overlay is a pointer barrier that blocks every point beneath its layer,
/// so the band order *is* the pointer modality rule:
/// `SCENE_BASE < SCENE_BAR < COMPLETION < TAB_OVERLAY < TAB_STRIP < APP_OVERLAY < APP_SUBOVERLAY < TOAST`.
pub mod layer {
    /// Scene-body surfaces (workspace-trust review, settings rows) sit strictly
    /// beneath the scene bar, tab overlays, tab strip, and app overlays.
    pub const TRUST_REVIEW: i32 = 15;
    pub const SETTINGS_ITEM: i32 = 16;
    /// Tier 2 scene bar (navigates within a thread; blocked by thread overlays).
    pub const SCENE_BAR: i32 = 19;
    /// Completion popup attached to the composer.
    pub const COMPLETION: i32 = 21;
    /// Recess backdrop beneath overlays (transparent to pointers).
    pub const BACKDROP: i32 = 29;
    /// A thread or scene surface: blocks the tab body and everything below.
    pub const TAB_OVERLAY: i32 = 30;
    /// The Tier 1 tab strip (its background; its affordances sit one above).
    pub const TAB_STRIP: i32 = 32;
    /// An app surface: blocks the whole frame, tab strip included. Its own
    /// hit-tested children sit one above it.
    pub const APP_OVERLAY: i32 = 35;
    /// App-modal sub-overlays (dropdowns, destructive confirmations) floating
    /// above an app dialog.
    pub const APP_SUBOVERLAY: i32 = 37;
    /// Non-modal notification layer (transparent to pointers).
    pub const TOAST: i32 = 50;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UiKey {
    Root,
    Transcript,
    Footer,
    Composer,
    Queue,
    Activity,
    ModelBar,
    Context,
    Performance,
    Connection,
    Sticky,
    Backdrop,
    Sheet(SheetKind),
    QuestionOption(usize),
    PermissionAction(usize),
    Completion,
    CompletionItem(usize),
    Overlay(OverlaySurface),
    ConfigDropdown,
    ProviderDelete,
    OauthUrl,
    OauthCode,
    Toast,
    /// The unread-fault badge in the TabBar right cluster (ADR-0131).
    NoticesBadge,
    /// The thread-scene workspace-trust review body.
    ///
    /// A pointer **barrier** over the body it replaced: the review offers no
    /// clickable rows of its own (its keys are the answer, and a stray click
    /// must not be one), and the transcript beneath is not on screen, so no
    /// click may reach it.
    TrustReview,
    SettingsCategory(usize),
    SettingsOption(usize),
    /// A visible (non-cursor) Settings detail row that exists only as a pointer
    /// hover target so the row under the mouse can light up.
    SettingsRow(usize),
    /// Tier 1: Client Global TabBar container (ADR-0039, ADR-0040, ADR-0060, ADR-0062).
    TabBar,
    /// An interactive Tab Bar item at the top of the viewport (ADR-0039, ADR-0040).
    TabBarItem(usize),
    /// Tier 1: the close mark inside a hovered Tab Bar pill (ADR-0219).
    ///
    /// Mounted only while the mark is painted, and mounted *after* its pill so
    /// the mark wins the hit test on its own column. A tab whose pointer path
    /// to closing it is a guess is a tab that gets closed by accident.
    TabBarClose(usize),
    /// Tier 1: the trailing add-tab affordance (`+`) (ADR-0235).
    TabBarAdd,
    /// Tier 1: the right-edge elastic help portal (`{key} help` / `{key}`),
    /// mounted only while painted (ADR-0245 `[INV-TAB-20]`).
    TabBarHelp,
    /// Tier 1: Interactive Tab Bar previous overflow button (`‹N`).
    TabBarPrev,
    /// Tier 1: Interactive Tab Bar next overflow button (`N›`).
    TabBarNext,
    /// Tier 1: Interactive Tab Bar overview switcher button (`[▾]`).
    TabBarOverview,
    /// Tier 2: Polymorphic SceneBar container background (ADR-0062, ADR-0092).
    SceneBar,
    /// Tier 2: SceneBar Back button affordance (`‹ Alt+[`) (ADR-0092).
    SceneHistoryBack,
    /// Tier 2: SceneBar Forward button affordance (`Alt+] ›`) (ADR-0092).
    SceneHistoryForward,
    /// Tier 2: SceneBar breadcrumb ancestor jump target at depth index (ADR-0092).
    SceneBreadcrumb(usize),
}

/// The application has one mounted UI runtime. Semantic text mappings travel
/// with its frame transaction but remain document data, not UI hit targets.
pub struct ComponentTree {
    pub runtime: UiRuntime<UiKey>,
    pub document: LayoutMap,
    pending_document: Option<LayoutMap>,
}

impl Default for ComponentTree {
    fn default() -> Self {
        Self {
            runtime: UiRuntime::default(),
            document: LayoutMap::new(),
            pending_document: None,
        }
    }
}

impl ComponentTree {
    pub fn new() -> Self {
        Self::default()
    }

    /// Opens a frame. Which components mount is decided by the render phase
    /// below; the scene — not an app-side modal flag — is the sole source of
    /// keyboard modality.
    pub fn begin(&mut self, viewport: Rect) {
        self.pending_document = None;
        self.runtime.begin(viewport);
        self.mount(UiKey::Root, viewport);
        self.mount(UiKey::Transcript, viewport);
        self.mount(UiKey::Footer, viewport);
        self.mount(UiKey::Composer, Rect::default());
    }

    pub fn stage_document(&mut self, document: LayoutMap) {
        self.pending_document = Some(document);
    }

    pub fn commit(&mut self) {
        if let Err(error) = self.runtime.commit() {
            // A rejected component tree is a layout/programming error. Report it and
            // keep the previous frame: crashing the TUI would destroy the session
            // state the user is looking at.
            tracing::error!(%error, "nuo tui: component tree rejected; frame not committed");
            return;
        }
        if let Some(document) = self.pending_document.take() {
            self.document = document;
        }
    }

    pub fn scene(&self) -> &Scene<UiKey> {
        self.runtime.presented()
    }

    /// Resolve the committed keyboard route for one event family.
    ///
    /// Returning owned keys keeps the scene borrow out of component handlers,
    /// which may mutate application state after routing has completed.
    pub fn keyboard_path_for(&self, family: u64) -> Vec<UiKey> {
        self.scene()
            .keyboard_path_for(self.runtime.focused(), family)
            .into_iter()
            .copied()
            .collect()
    }

    pub fn bounds(&self, key: UiKey) -> Option<Rect> {
        self.scene().rect(&key).filter(|rect| rect.area() > 0)
    }

    pub fn contains(&self, key: UiKey, x: u16, y: u16) -> bool {
        self.scene()
            .layout(&key)
            .is_some_and(|layout| layout.clip.contains(x, y))
    }

    pub fn target(&self, x: u16, y: u16) -> Option<UiKey> {
        self.runtime.pointer_target(x, y).copied()
    }

    pub fn modal_bounds(&self) -> Option<Rect> {
        self.scene()
            .paint_order()
            .rev()
            .find_map(|(key, layout)| matches!(key, UiKey::Overlay(_)).then_some(layout.bounds))
    }

    /// The clip region a mounted node may paint into.
    ///
    /// Read from the pending (current-frame) scene, matching what the paint
    /// phase renders — the presented scene only catches up at `commit`.
    pub fn clip_of(&self, key: UiKey) -> Option<Rect> {
        self.runtime
            .pending()
            .ok()
            .and_then(|scene| scene.layout(&key))
            .map(|layout| layout.clip)
    }

    pub fn mount(&mut self, key: UiKey, rect: Rect) {
        let (parent, layer, pointer, input, focusable) = match key {
            UiKey::Root => (
                None,
                0,
                PointerPolicy::Transparent,
                InputPolicy::None,
                false,
            ),
            UiKey::Transcript => (
                Some(UiKey::Root),
                1,
                PointerPolicy::Target,
                InputPolicy::Scope(family::TRANSCRIPT),
                true,
            ),
            UiKey::Footer => (
                Some(UiKey::Root),
                2,
                PointerPolicy::Transparent,
                InputPolicy::None,
                false,
            ),
            UiKey::Composer => (
                Some(UiKey::Footer),
                3,
                PointerPolicy::Target,
                InputPolicy::Scope(family::COMPOSER),
                true,
            ),
            UiKey::Queue | UiKey::Activity | UiKey::ModelBar => (
                Some(UiKey::Footer),
                3,
                PointerPolicy::Target,
                InputPolicy::None,
                false,
            ),
            UiKey::Context | UiKey::Performance | UiKey::Connection => (
                Some(UiKey::Footer),
                4,
                PointerPolicy::Target,
                InputPolicy::None,
                false,
            ),
            UiKey::Sticky => (
                Some(UiKey::Transcript),
                5,
                PointerPolicy::Target,
                InputPolicy::None,
                false,
            ),
            UiKey::Backdrop => (
                Some(UiKey::Root),
                layer::BACKDROP,
                PointerPolicy::Transparent,
                InputPolicy::None,
                false,
            ),
            UiKey::Sheet(kind) => (
                Some(UiKey::Footer),
                10,
                PointerPolicy::Target,
                if matches!(kind, SheetKind::Permission) {
                    // The pass-through sheet: it claims its own
                    // decision keys and the composer slot it occupies, but not
                    // the transcript family, so scroll/navigation below it
                    // stays live.
                    InputPolicy::Scope(family::SHEET | family::COMPOSER | family::COMPLETION)
                } else {
                    // Exclusive sheet: owns every keyboard family while up.
                    InputPolicy::Scope(u64::MAX)
                },
                true,
            ),
            UiKey::QuestionOption(_) => (
                Some(UiKey::Sheet(SheetKind::Question)),
                11,
                PointerPolicy::Target,
                InputPolicy::Bubble,
                true,
            ),
            UiKey::PermissionAction(_) => (
                Some(UiKey::Sheet(SheetKind::Permission)),
                11,
                PointerPolicy::Target,
                InputPolicy::Bubble,
                true,
            ),
            UiKey::Completion => (
                Some(UiKey::Composer),
                layer::COMPLETION,
                PointerPolicy::Target,
                InputPolicy::Scope(family::COMPLETION),
                false,
            ),
            UiKey::CompletionItem(_) => (
                Some(UiKey::Completion),
                layer::COMPLETION + 1,
                PointerPolicy::Target,
                InputPolicy::Bubble,
                false,
            ),
            // The barrier blocks every point beneath its layer, so the layer
            // *is* the modality (ADR-0288 `[INV-SURFACE-11]`): a thread surface
            // sits under the tab strip, which stays live above it; an app
            // surface sits over the strip and blocks the whole frame.
            UiKey::Overlay(overlay) => (
                Some(UiKey::Root),
                if overlay.scope().is_app_modal() {
                    layer::APP_OVERLAY
                } else {
                    layer::TAB_OVERLAY
                },
                PointerPolicy::Barrier,
                InputPolicy::Modal,
                true,
            ),
            UiKey::ConfigDropdown => (
                Some(UiKey::Root),
                layer::APP_SUBOVERLAY,
                PointerPolicy::Barrier,
                InputPolicy::Modal,
                true,
            ),
            UiKey::OauthUrl | UiKey::OauthCode => (
                Some(UiKey::Overlay(OverlaySurface::Sheet(
                    SurfaceSheetKind::OAuthPending,
                ))),
                layer::APP_OVERLAY + 1,
                PointerPolicy::Target,
                InputPolicy::None,
                false,
            ),
            UiKey::ProviderDelete => (
                Some(UiKey::Overlay(OverlaySurface::Dialog(
                    DialogKind::Connections,
                ))),
                layer::APP_SUBOVERLAY,
                PointerPolicy::Barrier,
                InputPolicy::Modal,
                true,
            ),
            UiKey::Toast => (
                Some(UiKey::Root),
                layer::TOAST,
                PointerPolicy::Transparent,
                InputPolicy::None,
                false,
            ),
            UiKey::TrustReview => (
                Some(UiKey::Root),
                layer::TRUST_REVIEW,
                PointerPolicy::Barrier,
                // Not `InputPolicy::Modal`: modality is scene-owned, and the
                // review is a scene *body*. Declaring it modal made the scene
                // stop being the keyboard owner, which is how the old
                // interstitial could swallow keys the head band above it had
                // already promised to the tab strip.
                InputPolicy::None,
                false,
            ),
            UiKey::SettingsCategory(_) | UiKey::SettingsOption(_) | UiKey::SettingsRow(_) => (
                Some(UiKey::Root),
                layer::SETTINGS_ITEM,
                PointerPolicy::Target,
                InputPolicy::Bubble,
                true,
            ),
            // Tier 1 — the tab strip — is the one piece of chrome above a
            // thread surface: switching away is how a tab-modal dialog is left
            // without being dismissed (ADR-0288 `[INV-SURFACE-11]`).
            UiKey::TabBar => (
                Some(UiKey::Root),
                layer::TAB_STRIP,
                PointerPolicy::Target,
                InputPolicy::None,
                false,
            ),
            UiKey::TabBarItem(_)
            | UiKey::TabBarClose(_)
            | UiKey::TabBarAdd
            | UiKey::TabBarHelp
            | UiKey::TabBarPrev
            | UiKey::TabBarNext
            | UiKey::TabBarOverview
            | UiKey::NoticesBadge => (
                Some(UiKey::Root),
                layer::TAB_STRIP + 1,
                PointerPolicy::Target,
                InputPolicy::None,
                true,
            ),
            // Tier 2 — the scene bar — navigates *within* the thread, so it is
            // part of what a thread surface blocks.
            UiKey::SceneBar => (
                Some(UiKey::Root),
                layer::SCENE_BAR,
                PointerPolicy::Target,
                InputPolicy::None,
                false,
            ),
            UiKey::SceneHistoryBack | UiKey::SceneHistoryForward | UiKey::SceneBreadcrumb(_) => (
                Some(UiKey::Root),
                layer::SCENE_BAR + 1,
                PointerPolicy::Target,
                InputPolicy::None,
                true,
            ),
        };
        // Popups and sheets retain logical ownership while escaping the
        // composer's narrow clip. All other children inherit clipping.
        let layout = if matches!(
            key,
            UiKey::Sheet(_) | UiKey::Completion | UiKey::ProviderDelete | UiKey::ConfigDropdown
        ) {
            LayoutBox::Viewport(rect)
        } else {
            LayoutBox::Placed(rect)
        };
        let result = if self
            .runtime
            .pending()
            .is_ok_and(|scene| scene.id(&key).is_some())
        {
            self.runtime.place(&key, layout)
        } else {
            let mut component = Component::new(key, parent, layout).layer(layer);
            component.pointer = pointer;
            component.input = input;
            component.focusable = focusable;
            self.runtime.mount(component)
        };
        if let Err(error) = result {
            // The component simply stays unmounted; the frame renders without it and
            // the next layout pass can still succeed.
            tracing::error!(?key, %error, "nuo tui: component rejected; not mounted");
        }
    }

    pub fn mount_completion(&mut self, rect: Rect) {
        self.mount(UiKey::Completion, rect);
    }

    /// Paint a mounted component.
    ///
    /// Painting a key that was never mounted is a caller bug, and `R` cannot be
    /// fabricated for a skipped paint, so this is the one place in the render facade
    /// that must fail loudly instead of degrading.
    ///
    /// # Clipping
    ///
    /// `graticule::Paint` exposes cell writes but not the [`Widget`](graticule::Widget)
    /// contract, while this shell's renderers are widget-based and take a
    /// [`graticule::Frame`]. The scene's clip is therefore honoured by rendering into
    /// a scratch grid the size of the frame — so every absolute coordinate is
    /// unchanged — and blitting only the clip region back. When the node's clip
    /// covers the whole frame the blit is skipped and the painter writes
    /// straight through, so the common case pays nothing.
    #[allow(clippy::panic)]
    pub fn paint<R>(
        &self,
        frame: &mut graticule::Frame<'_>,
        key: UiKey,
        painter: impl FnOnce(&mut graticule::Frame<'_>) -> R,
    ) -> R {
        let clip = self
            .clip_of(key)
            .unwrap_or_else(|| panic!("cannot paint {key:?}: not mounted"));
        let area = frame.area();
        if clip == area {
            return painter(frame);
        }
        let mut scratch = graticule::CellGrid::new(area.width, area.height);
        let mut damage = graticule::Damage::new(area.height);
        let painted = {
            let mut scratch_frame = graticule::Frame::new(&mut scratch, &mut damage);
            painter(&mut scratch_frame)
        };
        frame.paint(clip, |paint| {
            for y in clip.y..clip.bottom() {
                for x in clip.x..clip.right() {
                    if let Some(cell) = scratch.get(x, y) {
                        paint.set(x, y, cell.clone());
                    }
                }
            }
        });
        painted
    }
    pub fn mount_completion_item(&mut self, index: usize, rect: Rect) {
        self.mount(UiKey::CompletionItem(index), rect);
    }
    pub fn mount_question_option(&mut self, hit: QuestionOptionHit) {
        self.mount(UiKey::QuestionOption(hit.option_index), hit.rect);
    }
    pub fn mount_permission_action(&mut self, hit: PermissionActionHit) {
        self.mount(UiKey::PermissionAction(hit.action_index), hit.rect);
    }
    pub fn mount_permission_sheet(&mut self, rect: Rect) {
        self.mount(UiKey::Sheet(SheetKind::Permission), rect);
    }
    pub fn mount_oauth_url(&mut self, rect: Rect) {
        self.mount(UiKey::OauthUrl, rect);
    }
    pub fn mount_oauth_code(&mut self, rect: Rect) {
        self.mount(UiKey::OauthCode, rect);
    }
    pub fn mount_oauth_modal(&mut self, rect: Rect) {
        self.mount(
            UiKey::Overlay(OverlaySurface::Sheet(SurfaceSheetKind::OAuthPending)),
            rect,
        );
    }

    pub fn completion_item_at(&self, x: u16, y: u16) -> Option<usize> {
        match self.target(x, y) {
            Some(UiKey::CompletionItem(i)) => Some(i),
            _ => None,
        }
    }
    pub fn completion_menu_contains(&self, x: u16, y: u16) -> bool {
        self.contains(UiKey::Completion, x, y)
    }
    pub fn permission_sheet_contains(&self, x: u16, y: u16) -> bool {
        self.contains(UiKey::Sheet(SheetKind::Permission), x, y)
    }
    pub fn oauth_modal_contains(&self, x: u16, y: u16) -> bool {
        self.contains(
            UiKey::Overlay(OverlaySurface::Sheet(SurfaceSheetKind::OAuthPending)),
            x,
            y,
        )
    }
    pub fn question_option_at(&self, x: u16, y: u16) -> Option<QuestionOptionHit> {
        match self.target(x, y) {
            Some(UiKey::QuestionOption(option_index)) => self
                .bounds(UiKey::QuestionOption(option_index))
                .map(|rect| QuestionOptionHit { option_index, rect }),
            _ => None,
        }
    }
    pub fn permission_action_at(&self, x: u16, y: u16) -> Option<PermissionActionHit> {
        match self.target(x, y) {
            Some(UiKey::PermissionAction(action_index)) => self
                .bounds(UiKey::PermissionAction(action_index))
                .map(|rect| PermissionActionHit { action_index, rect }),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_sheet_routes_decisions_to_sheet_and_scroll_to_transcript() {
        let mut ui = ComponentTree::new();
        let viewport = Rect::new(0, 0, 80, 24);
        ui.begin(viewport);
        ui.mount(UiKey::Sheet(SheetKind::Permission), viewport);
        ui.commit();

        assert_eq!(
            ui.keyboard_path_for(family::SHEET),
            vec![UiKey::Sheet(SheetKind::Permission)]
        );
        assert_eq!(
            ui.keyboard_path_for(family::COMPOSER),
            vec![UiKey::Sheet(SheetKind::Permission)]
        );
        assert_eq!(
            ui.keyboard_path_for(family::TRANSCRIPT),
            vec![UiKey::Transcript]
        );
    }

    /// ADR-0288 `[INV-SURFACE-11]`: what a surface blocks is its subject. A
    /// thread surface leaves the tab strip live — leaving the tab is how a
    /// tab-modal dialog is set aside — while an app surface blocks the whole
    /// frame. The scene bar navigates *within* the thread, so it is blocked by
    /// both.
    #[test]
    fn a_thread_surface_leaves_the_tab_strip_live_and_an_app_surface_blocks_it() {
        for (overlay, strip_live) in [
            (OverlaySurface::Dialog(DialogKind::ContextPlan), true),
            (OverlaySurface::Dialog(DialogKind::HistorySearch), true),
            (OverlaySurface::Dialog(DialogKind::Models), false),
            (
                OverlaySurface::Sheet(SurfaceSheetKind::CustomProvider),
                false,
            ),
        ] {
            let mut ui = ComponentTree::new();
            let viewport = Rect::new(0, 0, 80, 24);
            ui.begin(viewport);
            ui.mount(UiKey::Overlay(overlay), viewport);
            ui.mount(UiKey::TabBar, Rect::new(0, 0, 80, 1));
            ui.mount(UiKey::TabBarItem(1), Rect::new(10, 0, 12, 1));
            ui.mount(UiKey::SceneBar, Rect::new(0, 1, 80, 1));
            ui.mount(UiKey::SceneBreadcrumb(0), Rect::new(4, 1, 8, 1));
            ui.mount(UiKey::Overlay(overlay), Rect::new(20, 5, 40, 10));
            ui.commit();

            let expected_on_strip = if strip_live {
                UiKey::TabBarItem(1)
            } else {
                UiKey::Overlay(overlay)
            };
            assert_eq!(ui.target(12, 0), Some(expected_on_strip), "{overlay:?}");
            assert_eq!(
                ui.target(5, 1),
                Some(UiKey::Overlay(overlay)),
                "{overlay:?}: the scene bar is part of what any surface blocks"
            );
            assert_eq!(
                ui.target(30, 8),
                Some(UiKey::Overlay(overlay)),
                "{overlay:?}: the panel itself"
            );
        }
    }

    #[test]
    fn trust_review_and_settings_rows_sit_below_overlays_and_tab_strip() {
        let mut ui = ComponentTree::new();
        let viewport = Rect::new(0, 0, 80, 24);
        ui.begin(viewport);
        ui.mount(UiKey::TrustReview, Rect::new(0, 1, 80, 23));
        ui.mount(UiKey::SettingsRow(0), Rect::new(2, 4, 40, 1));
        ui.mount(UiKey::TabBar, Rect::new(0, 0, 80, 1));
        ui.mount(UiKey::TabBarItem(0), Rect::new(0, 0, 10, 1));
        let app_overlay = OverlaySurface::Dialog(DialogKind::Models);
        ui.mount(UiKey::Overlay(app_overlay), viewport);
        ui.commit();

        assert_eq!(ui.target(10, 4), Some(UiKey::Overlay(app_overlay)));
        assert_eq!(ui.target(4, 0), Some(UiKey::Overlay(app_overlay)));
    }

    #[test]
    fn exclusive_component_terminates_every_keyboard_route() {
        let mut ui = ComponentTree::new();
        let viewport = Rect::new(0, 0, 80, 24);
        ui.begin(viewport);
        ui.mount(UiKey::ConfigDropdown, viewport);
        ui.commit();

        for family in [
            family::SHEET,
            family::COMPOSER,
            family::TRANSCRIPT,
            family::COMPLETION,
        ] {
            assert_eq!(ui.keyboard_path_for(family), vec![UiKey::ConfigDropdown]);
        }
    }
}
