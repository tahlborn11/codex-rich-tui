//! Clipboard completions belong to the transcript view that started them.

use super::*;
use crate::app::test_support::make_test_app;
use crate::chatwidget::tests::make_chatwidget_manual_with_sender;
use crate::clipboard_copy::CopyFormat;
use crate::clipboard_copy::CopyStatus;
use crate::history_cell::AgentMarkdownCell;
use crate::transcript_view::ViewAction;
use crate::tui::Tui;
use crossterm::event::KeyModifiers;
use crossterm::event::MouseButton;
use crossterm::event::MouseEvent;
use crossterm::event::MouseEventKind;
use ratatui::buffer::Buffer;
use ratatui::layout::Position;
use ratatui::layout::Rect;
use std::path::Path;
use std::sync::Arc;

fn mouse(kind: MouseEventKind, position: Position) -> MouseEvent {
    MouseEvent {
        kind,
        column: position.x,
        row: position.y,
        modifiers: KeyModifiers::NONE,
    }
}

fn start_code_copy(view: &mut ThreadView, tui: &mut Tui) -> u64 {
    let area = Rect::new(
        /*x*/ 0, /*y*/ 0, /*width*/ 48, /*height*/ 8,
    );
    let mut buffer = Buffer::empty(area);
    view.transcript_view
        .render(area, &mut buffer, &view.transcript_cells);
    let icon = area
        .positions()
        .find(|position| buffer[*position].symbol() == "⎘")
        .expect("code copy control should render");
    let action = view.transcript_view.handle_mouse(
        mouse(MouseEventKind::Down(MouseButton::Left), icon),
        &view.transcript_cells,
    );
    assert!(matches!(action, Some(ViewAction::Changed)));
    let action = view.transcript_view.handle_mouse(
        mouse(MouseEventKind::Up(MouseButton::Left), icon),
        &view.transcript_cells,
    );
    let ViewAction::CopyCode(text) = action.expect("code copy release should have an action")
    else {
        panic!("code copy release should copy code");
    };
    let result = tui.copy_transcript_selection(&text, CopyFormat::PlainText);
    assert_eq!(
        view.transcript_view.show_code_copy_result(&result),
        None,
        "in-memory clipboard delivery stays pending until App polls it"
    );
    let Ok(CopyStatus::Pending(id)) = result else {
        panic!("code copy should queue an explicit clipboard request");
    };
    id
}

#[tokio::test]
async fn hidden_code_copy_owner_consumes_its_completion_after_switching_views() -> Result<()> {
    let mut app = make_test_app().await;
    let mut tui = crate::tui::test_support::make_test_tui()?;
    tui.set_owned_screen(/*owned*/ true)?;

    let owner = ThreadId::new();
    let other = ThreadId::new();
    app.bind_thread_view(Some(owner));
    app.bind_task_root(owner);
    app.transcript_cells = vec![Arc::new(AgentMarkdownCell::new(
        "```text\nowner\n```".into(),
        Path::new("/"),
    ))];
    let owner_request = start_code_copy(app.thread_views.current_mut(), &mut tui);

    let (other_widget, _, _, _) = make_chatwidget_manual_with_sender().await;
    let other_key = app.thread_view_key(other);
    app.insert_attached_widget(other_key, other_widget, app.task_root);
    app.view_for_thread_mut(other)
        .expect("other view")
        .transcript_cells = vec![Arc::new(AgentMarkdownCell::new(
        "```text\nother\n```".into(),
        Path::new("/"),
    ))];
    assert!(
        app.view_for_thread(owner).is_some(),
        "owner must be resident before switching"
    );
    assert!(
        app.thread_views.switch(other_key).is_some(),
        "the other resident view should become selected"
    );
    assert!(
        app.view_for_thread(owner).is_some(),
        "switching views must retain the pending copy owner"
    );

    app.finish_clipboard(&mut tui, &TuiEvent::Draw);

    let completion = &(owner_request, Ok(CopyStatus::Confirmed));
    assert_eq!(
        app.view_for_thread_mut(owner)
            .expect("hidden owner view")
            .transcript_view
            .finish_code_copy(completion, /*current*/ false),
        None,
        "the hidden owner must consume its completion during App dispatch"
    );
    assert_eq!(
        app.view_for_thread_mut(other)
            .expect("selected other view")
            .transcript_view
            .finish_code_copy(completion, /*current*/ true),
        None,
        "an unrelated selected view must not inherit another view's completion"
    );
    Ok(())
}
