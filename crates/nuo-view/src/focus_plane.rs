//! Keyboard-ownership presentation for the chat scene (ADR-0145).
//!
//! The Thread scene hosts two **peer** planes and exactly one owns the keyboard.
//! The composer has always said so in the background channel — a lit
//! `input_surface()` panel against a recessed `input_surface_inactive()` one.
//! The transcript said so only in the foreground channel, and only *sometimes*:
//! a hue tint on one summary line, suppressed entirely on an expanded step.
//!
//! This module owns the transcript's half, and it states it as two facts at two
//! scales:
//!
//! | State | Cue |
//! | --- | --- |
//! | `FocusPlane::Composer` | nothing — the composer's lit panel is the cue |
//! | `FocusPlane::Transcript` (browse) | the **focus lift**: every background of the frame raised one quiet step |
//! | `FocusPlane::Transcript` (entry) | the lift, plus one **marker cell** in that entry's gutter |
//!
//! The lift is what makes the crossing itself visible: `Shift-Tab` lands on
//! *browse* (no entry highlighted), so an entry-only cue would leave the primary
//! gesture with nothing to show for it. Being a whole-surface state, it carries
//! the cue in *area* rather than in contrast — which is why the step is small and
//! why it composes with every tone the renderers resolved for the page instead of
//! inverting them.
//!
//! ## Why the lift covers the frame, not the transcript band
//!
//! The first shape lifted `transcript_area` only, on the reading that the
//! transcript plane owns the transcript. On screen that produced the opposite of
//! a cue: the head band and the footer stack stayed at the old page tone, so one
//! screen carried **three** page levels separated by two full-width hard edges
//! with no glyph to explain either of them, and the composer panel — recessed
//! *below* the unlifted page — ended up brighter than the page it sat on. A focus
//! state is a property of the screen, so it moves every background the screen
//! paints; only then is there a single page tone for the composer's panel and the
//! raised cards to be measured against.
//!
//! ## Why not a rail, and why not a band
//!
//! The first implementation painted the two gutter columns down the entire
//! viewport. That reads as two stray vertical bars: the cue exists at the
//! extreme left and right of the pane and is *absent* everywhere the user is
//! actually looking. The natural reading of "the keyboard is in this pane" is a
//! property of the pane's surface, not of its border — the composer does not
//! outline itself, it *is* a lit panel.
//!
//! The entry half has the mirror-image problem: a header row is the busiest
//! thing on the page (disclosure luminance × lifecycle hue × interaction), so a
//! background behind it has to invert everything the renderers resolved on
//! purpose. One marker cell in the reserved gutter says the same thing and
//! touches nothing.
//!
//! The rail survives in exactly one place — [`FocusCue::Rail`] — because a
//! palette that cannot raise its page still has to announce the plane somehow.

use graticule_canvas::{Frame, Rect};
use nuo_ui_primitives::theme::Theme;

/// Which peer plane owns the keyboard.
///
/// The shell owns the authoritative [`Focus`](../focus) value; this is its
/// paint-time projection, because a presentation substrate must not depend on
/// the shell's interaction state machine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FocusPlane {
    /// The composer owns the keyboard: keystrokes land in the draft.
    #[default]
    Composer,
    /// The transcript owns the keyboard: keystrokes inspect the stream.
    Transcript,
}

impl FocusPlane {
    pub const fn is_transcript(self) -> bool {
        matches!(self, FocusPlane::Transcript)
    }
}

/// The part of the cue that **cannot** come from the theme, decided once from the
/// **base** palette.
///
/// The decision has to be made from the base theme and then carried: a lifted
/// theme's `app_bg` already *is* the lifted page, so asking it again reports no
/// headroom. Every caller used to have to remember that, and remembering is not a
/// mechanism — so the question is asked once, here, and the answer travels with the
/// theme it belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusCue {
    /// The composer owns the keyboard: paint nothing.
    None,
    /// The transcript owns the keyboard and the palette carried the lift: every
    /// background is already raised through [`FramePaint::theme`], so there is
    /// nothing left to paint.
    Lift,
    /// The transcript owns the keyboard and the palette cannot raise the page (its
    /// page *is* the terminal's own background, or its bands have no headroom): the
    /// pane's gutter columns carry the cue instead.
    Rail,
}

impl FocusCue {
    /// Whether this cue is carried entirely by the theme (nothing left to paint).
    pub const fn is_theme_carried(self) -> bool {
        matches!(self, FocusCue::None | FocusCue::Lift)
    }
}

/// One frame's paint contract for keyboard ownership: the theme every renderer must
/// use, plus the cue that theme cannot carry.
///
/// This is the whole-frame cue done at the **source**. The renderers already paint
/// the page tone, the code bands, the cards, the composer panel and the selection
/// *through a theme struct*, so lifting the struct means they paint the lifted frame
/// directly. The cue then costs one struct copy per frame instead of a per-cell
/// restyle over the viewport, which measured at ~5.8 ms on a 400x120 frame — thirteen
/// times the cost of painting the entire frame, and not something to spend on a focus
/// indicator.
///
/// The equivalence with a per-cell restyle is what makes this safe at the source at
/// all, and it is asserted by
/// `nuo_ui_primitives::theme::tests::frame_lifted_theme_matches_a_cell_wise_restyle`:
/// every **background** moves by the same delta, every **foreground** stays put, and
/// so every separation on the frame survives exactly. Foregrounds are semantic — a
/// running hue or a muted rung means the same thing at either page level — which is
/// why only the background half moves.
///
/// **Every** paint of the cue goes through this type rather than through a bare
/// `&Theme`: the cue's rail and the entry marker must be drawn from the *frame's*
/// theme, and a free `&Theme` parameter is an invitation to pass the base palette and
/// punch an unlifted notch into a lifted frame. Here that argument does not exist.
#[derive(Clone, Copy)]
pub struct FramePaint {
    theme: Theme,
    cue: FocusCue,
}

impl FramePaint {
    /// Resolve the paint contract for `plane` from the **base** palette.
    ///
    /// The palette is measured exactly once: the headroom walk that decides *whether*
    /// a lift is possible is the same walk that produces its magnitude, so the frame
    /// pays for it once rather than once per question.
    pub fn resolve(theme: &Theme, plane: FocusPlane) -> Self {
        if !plane.is_transcript() {
            return Self {
                theme: *theme,
                cue: FocusCue::None,
            };
        }
        match theme.focus_lift_delta() {
            Some(delta) => Self {
                theme: theme.frame_lifted_by(delta),
                cue: FocusCue::Lift,
            },
            None => Self {
                theme: *theme,
                cue: FocusCue::Rail,
            },
        }
    }

    /// The theme every renderer of this frame must paint with.
    pub const fn theme(&self) -> &Theme {
        &self.theme
    }

    /// The cue the theme could not carry.
    pub const fn cue(&self) -> FocusCue {
        self.cue
    }

    /// Paint the part of the cue the theme cannot express.
    ///
    /// `area` is the whole stage body and `band` its inset content rect; the rail
    /// occupies `[area.x, band.x)` and `[band.right(), area.right())` over the band's
    /// rows. Both are rects the layout already resolved, so the cue tracks whatever
    /// inset was actually applied rather than a design token that could drift.
    ///
    /// A no-op for the theme-carried cues — the frame was already painted at the
    /// lifted tone by its first fill — so a caller can call it unconditionally.
    ///
    /// Zero-layout: no cell added, no column moved, no glyph changed.
    pub fn paint_cue(self, frame: &mut Frame<'_>, area: Rect, band: Rect) {
        if self.cue.is_theme_carried() {
            return;
        }
        draw_rail(frame, area, band, &self.theme);
    }

    /// Paint the **entry marker** for the highlighted entry whose header row is at
    /// `row`: one vertical accent bar in the entry's reserved left gutter.
    ///
    /// The gutter is `[area.x, band.x)`, i.e. the columns the transcript layout
    /// reserves and no content ever paints into, so the marker costs no columns and
    /// cannot collide with text. `area`/`band` are the two rects the layout already
    /// resolved, so the marker tracks whatever inset was actually applied rather than
    /// a design token that could drift from it.
    ///
    /// The cell's background is this contract's page, so it blends into the frame
    /// instead of punching an unlifted notch in it.
    ///
    /// Degrades to nothing when there is no gutter (a full-width transcript has no
    /// margin to annotate) rather than wrapping onto the content edge, where it would
    /// cover the first character of the row. On the composer plane there is no entry
    /// to mark, so the caller's `focused_entry` is already `None` — this method cannot
    /// conjure one.
    pub fn paint_entry_marker(self, frame: &mut Frame<'_>, area: Rect, band: Rect, row: u16) {
        if self.cue == FocusCue::None || band.x <= area.x || row < band.y || row >= band.bottom() {
            return;
        }
        let style = self.theme.entry_marker_style();
        // Sit immediately against the content: a marker separated from what it marks
        // by a column of background reads as an unrelated artifact.
        frame.put(band.x - 1, row, style, self.theme.entry_marker_glyph());
    }
}

/// The `Reset`-surface fallback: the pane's two gutter columns in
/// [`Theme::focus_rail_style`], spanning the content rows only.
///
/// It is confined to `band.y..band.bottom()` so the cue can never bleed into the
/// footer stack below the transcript band.
fn draw_rail(frame: &mut Frame<'_>, outer: Rect, band: Rect, theme: &Theme) {
    if band.is_empty() || band.width == 0 || band.y < outer.y {
        return;
    }
    let style = theme.focus_rail_style();
    // Derived from the two rects rather than from the inset token, so the cue tracks
    // whatever gutter the layout actually left. One `fill` per gutter column band
    // rather than a `put` per cell: this path runs on every frame for the profiles
    // that cannot carry a lift, so it must not be a viewport walk.
    let left_end = band.x.min(outer.right());
    let right_start = band.right().min(outer.right());
    let rows = band.y..band.bottom().min(outer.bottom());
    if rows.is_empty() {
        return;
    }
    let top = rows.start;
    let height = rows.end - rows.start;
    if left_end > outer.x {
        let rect = Rect::new(outer.x, top, left_end - outer.x, height);
        frame.paint(rect, |paint| paint.fill(rect, style));
    }
    if outer.right() > right_start {
        let rect = Rect::new(right_start, top, outer.right() - right_start, height);
        frame.paint(rect, |paint| paint.fill(rect, style));
    }
}

#[cfg(test)]
mod tests;
