//! Help reference scene actions (ADR-0288).
//!
//! The reference tab is a reading surface: arrows move a selected row, Enter
//! expands its detail, `/` filters, Tab cycles facets, and a wheel scrolls
//! without moving the selection. These handlers live here rather than in the
//! already-large dispatcher so `actions/mod.rs` stays under its size ceiling
//! ([INV-SIZE-01], ADR-0186).

use super::*;

/// Route the shared scroll actions into the Help reference tab.
///
/// `Wheel` scrolls the page without moving the selection; the arrow keys are
/// mapped to [`InputAction::HelpSelectPrev`] / [`InputAction::HelpSelectNext`]
/// by the Help scene's own key scheme.
pub(super) fn apply_help_scroll(app: &mut App, action: &input::InputAction) -> bool {
    let page = app.surfaces.help_reference.body_height.max(1) as usize;
    let scroll = &mut app.surfaces.help_reference.scroll;
    match action {
        input::InputAction::ScrollUp => *scroll = scroll.saturating_sub(1),
        input::InputAction::ScrollDown => *scroll = scroll.saturating_add(1),
        input::InputAction::ScrollPageUp => *scroll = scroll.saturating_sub(page),
        input::InputAction::ScrollPageDown => *scroll = scroll.saturating_add(page),
        input::InputAction::ScrollTop => *scroll = 0,
        input::InputAction::ScrollBottom => *scroll = usize::MAX,
        input::InputAction::Wheel { up, .. } => {
            app.surfaces.help_reference.follow_selection = false;
            if *up {
                *scroll = scroll.saturating_sub(3);
            } else {
                *scroll = scroll.saturating_add(3);
            }
        }
        _ => return false,
    }
    true
}

/// Handle one Help-scene action. Returns `false` for every action that is not
/// part of the reference surface's vocabulary.
pub(super) fn handle_help_action(app: &mut App, action: &input::InputAction) -> bool {
    let state = &mut app.surfaces.help_reference;
    match action {
        input::InputAction::HelpFilterOpen => {
            state.filtering = true;
            state.selected = 0;
            state.expanded = false;
            state.follow_selection = true;
        }
        input::InputAction::HelpToggleDetail => {
            if state.filtering {
                state.filtering = false;
            } else {
                state.expanded = !state.expanded;
                state.follow_selection = true;
            }
        }
        input::InputAction::HelpSelectPrev => {
            state.selected = state.selected.saturating_sub(1);
            state.expanded = false;
            state.follow_selection = true;
        }
        input::InputAction::HelpSelectNext => {
            let last = state.row_count.saturating_sub(1);
            state.selected = (state.selected + 1).min(last);
            state.expanded = false;
            state.follow_selection = true;
        }
        input::InputAction::HelpSelectPagePrev => {
            let page = state.body_height.max(1) as usize;
            state.selected = state.selected.saturating_sub(page);
            state.expanded = false;
            state.follow_selection = true;
        }
        input::InputAction::HelpSelectPageNext => {
            let page = state.body_height.max(1) as usize;
            let last = state.row_count.saturating_sub(1);
            state.selected = (state.selected + page).min(last);
            state.expanded = false;
            state.follow_selection = true;
        }
        input::InputAction::HelpSelectFirst => {
            state.selected = 0;
            state.expanded = false;
            state.follow_selection = true;
        }
        input::InputAction::HelpSelectLast => {
            state.selected = state.row_count.saturating_sub(1);
            state.expanded = false;
            state.follow_selection = true;
        }
        input::InputAction::HelpFilterChar(c) => {
            state.query.push(*c);
            state.filtering = true;
            state.scroll = 0;
            state.selected = 0;
            state.expanded = false;
            state.follow_selection = true;
        }
        input::InputAction::HelpFilterBackspace => {
            state.query.pop();
            state.filtering = true;
            state.scroll = 0;
            state.selected = 0;
            state.expanded = false;
            state.follow_selection = true;
        }
        input::InputAction::HelpFacetNext => {
            state.facet = state.facet.next();
            state.scroll = 0;
            state.selected = 0;
            state.expanded = false;
            state.follow_selection = true;
        }
        input::InputAction::CloseHelpScene => {
            // Esc is staged: clear a non-empty query, then a non-All facet,
            // then close the tab (ADR-0288). The borrow of `state` ends before
            // the tab close.
            if !state.query.is_empty() {
                state.query.clear();
                state.filtering = false;
                state.scroll = 0;
                state.selected = 0;
                state.expanded = false;
                state.follow_selection = true;
            } else if state.facet != crate::shell::app::state::HelpFacet::All {
                state.facet = crate::shell::app::state::HelpFacet::All;
                state.scroll = 0;
                state.selected = 0;
                state.expanded = false;
                state.follow_selection = true;
            } else {
                let idx = app.surfaces.surfaces.active_tab_index();
                app.close_tab(idx);
            }
        }
        _ => return false,
    }
    true
}
