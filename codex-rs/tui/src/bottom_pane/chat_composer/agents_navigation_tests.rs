use super::tests::new_test_composer;
use super::tests::snapshot_composer_state_with_width;
use super::tests::type_chars_humanlike;
use super::*;
use assert_matches::assert_matches;
use codex_config::types::KeybindingSpec;
use codex_config::types::KeybindingsSpec;
use codex_config::types::TuiKeymap;
use pretty_assertions::assert_eq;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

fn rendered_rows(composer: &ChatComposer, width: u16, height: u16) -> Vec<String> {
    let area = Rect::new(0, 0, width, height);
    let mut buffer = Buffer::empty(area);
    composer.render(area, &mut buffer);
    (0..height)
        .map(|y| {
            (0..width)
                .map(|x| buffer[(x, y)].symbol().chars().next().unwrap_or(' '))
                .collect()
        })
        .collect()
}

#[test]
fn parent_owned_thread_allows_local_commands() {
    for (command, expected) in [
        ("/agents", SlashCommand::Agents),
        ("/subagents", SlashCommand::MultiAgents),
        ("/side", SlashCommand::Side),
        ("/btw", SlashCommand::Btw),
        ("/diff ", SlashCommand::Diff),
        ("/daemon", SlashCommand::Daemon),
        ("/rc", SlashCommand::Rc),
        ("/remote", SlashCommand::Rc),
        ("/warnings", SlashCommand::Warnings),
    ] {
        let (mut composer, _rx) = new_test_composer();
        composer.set_parent_owned_thread();
        composer.set_text_content(command.to_string(), Vec::new(), Vec::new());

        assert_eq!(
            composer.handle_submission(/*should_queue*/ false).0,
            InputResult::Command(expected)
        );
    }

    for (command, args) in [
        (SlashCommand::Title, "model"),
        (SlashCommand::Statusline, "model --no-colors"),
        (SlashCommand::Rc, "invalid"),
    ] {
        let (mut composer, _rx) = new_test_composer();
        composer.set_parent_owned_thread();
        let name = command.command();
        composer.set_text_content(format!("/{name} {args}"), Vec::new(), Vec::new());

        assert_eq!(
            composer.handle_key_event(KeyCode::Enter.into()).0,
            InputResult::CommandWithArgs(command, args.into(), Vec::new())
        );
    }
}

#[test]
fn parent_owned_thread_allows_safe_command_selected_from_prefix() {
    let (mut composer, _rx) = new_test_composer();
    composer.set_parent_owned_thread();
    type_chars_humanlike(&mut composer, &['/', 'a', 'g']);

    let result = composer
        .handle_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
        .0;

    assert_eq!(result, InputResult::Command(SlashCommand::Agents));
}

#[test]
fn left_navigates_only_from_an_empty_prompt() {
    let (mut composer, mut events) = new_test_composer();
    composer.command_center_enabled = true;
    composer.insert_str("ab");
    composer.handle_key_event(KeyCode::Left.into());
    composer.insert_str("!");
    assert_eq!(composer.current_text(), "a!b");
    assert!(events.try_recv().is_err());

    composer.clear_for_ctrl_c();
    for kind in [KeyEventKind::Repeat, KeyEventKind::Release] {
        composer.handle_key_event(KeyEvent::new_with_kind(
            KeyCode::Left,
            KeyModifiers::NONE,
            kind,
        ));
    }
    assert!(events.try_recv().is_err());
    composer.handle_key_event(KeyCode::Left.into());
    assert_matches!(
        events.try_recv(),
        Ok(AppEvent::OpenAgentsOverviewFromKey(_))
    );
}

#[test]
fn left_respects_attachments_pastes_and_other_input_surfaces() {
    let setups: [fn(&mut ChatComposer); 4] = [
        |composer| composer.config = ChatComposerConfig::plain_text(),
        |composer| composer.set_remote_image_urls(vec!["https://example.com/image.png".into()]),
        |composer| {
            composer.handle_key_event(KeyCode::Char('x').into());
        },
        |composer| {
            composer.handle_key_event(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL));
        },
    ];
    for setup in setups {
        let (mut composer, mut events) = new_test_composer();
        composer.command_center_enabled = true;
        setup(&mut composer);
        composer.handle_key_event(KeyCode::Left.into());
        assert!(
            !std::iter::from_fn(|| events.try_recv().ok())
                .any(|event| matches!(event, AppEvent::OpenAgentsOverviewFromKey(_)))
        );
    }
}

#[test]
fn agents_navigation_hint_snapshots() {
    for name in [
        "agents_navigation_enabled",
        "agents_navigation_help",
        "agents_navigation_status",
        "agents_navigation_vim",
    ] {
        snapshot_composer_state_with_width(
            name,
            /*width*/ 80,
            /*enhanced_keys_supported*/ false,
            |composer| {
                composer.command_center_enabled = true;
                match name {
                    "agents_navigation_vim" => {
                        composer.set_vim_enabled(/*enabled*/ true);
                    }
                    "agents_navigation_help" => {
                        composer.handle_key_event(KeyCode::Char('?').into());
                    }
                    "agents_navigation_status" => {
                        composer.set_status_line_enabled(/*enabled*/ true);
                        composer.set_status_line(Some(Line::from("model · project").into()));
                    }
                    _ => {}
                }
            },
        );
    }
}

#[test]
fn left_respects_editor_and_edit_history_remaps() {
    use codex_config::types::KeybindingSpec;
    use codex_config::types::KeybindingsSpec;
    use codex_config::types::TuiKeymap;

    for vim in [false, true] {
        let (mut composer, mut events) = new_test_composer();
        composer.command_center_enabled = true;
        composer.insert_str("previous");
        composer.handle_key_event(KeyCode::Enter.into());
        let mut config = TuiKeymap::default();
        if vim {
            config.vim_normal.move_left = Some(KeybindingsSpec::Many(vec![
                KeybindingSpec("ctrl-c".into()),
                KeybindingSpec("ctrl-d".into()),
                KeybindingSpec("h".into()),
            ]));
            config.vim_normal.move_up = Some(KeybindingsSpec::One(KeybindingSpec("left".into())));
        } else {
            config.editor.move_left = Some(KeybindingsSpec::One(KeybindingSpec("ctrl-b".into())));
            config.editor.move_up = Some(KeybindingsSpec::One(KeybindingSpec("left".into())));
        }
        composer.set_keymap_bindings(&RuntimeKeymap::from_config(&config).unwrap());
        composer.set_vim_enabled(vim);
        assert_eq!(
            composer.footer_props().key_hints.agents,
            vim.then(|| key_hint::plain(KeyCode::Char('h')).into())
        );
        composer.handle_key_event(KeyCode::Left.into());
        assert_eq!(composer.current_text(), "previous");
        assert!(events.try_recv().is_err());
    }
}

#[test]
fn text_entry_keeps_ctrl_b_in_the_editor() {
    for vim in [false, true] {
        let (mut composer, mut events) = new_test_composer();
        composer.command_center_enabled = true;
        composer.set_vim_enabled(vim);
        composer.resume_text_entry();
        composer.handle_key_event(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::CONTROL));
        assert!(events.try_recv().is_err());
    }
}

#[test]
fn vim_h_opens_agents_only_from_empty_normal_mode() {
    for key in [KeyCode::Left, KeyCode::Char('h')] {
        let (mut composer, mut events) = new_test_composer();
        composer.command_center_enabled = true;
        composer.set_vim_enabled(/*enabled*/ true);
        composer.handle_key_event(key.into());
        assert_matches!(
            events.try_recv(),
            Ok(AppEvent::OpenAgentsOverviewFromKey(_))
        );
    }

    let setups: [fn(&mut ChatComposer); 5] = [
        |composer| composer.resume_text_entry(),
        |composer| composer.insert_str("draft"),
        |composer| composer.command_center_enabled = false,
        |composer| {
            composer.handle_key_event(KeyCode::Char('d').into());
        },
        |composer| composer.set_remote_image_urls(vec!["https://example.com/image.png".into()]),
    ];
    for setup in setups {
        let (mut composer, mut events) = new_test_composer();
        composer.command_center_enabled = true;
        composer.set_vim_enabled(/*enabled*/ true);
        setup(&mut composer);
        composer.handle_key_event(KeyCode::Char('h').into());
        assert!(events.try_recv().is_err());
    }
}

#[test]
fn vim_horizontal_agents_navigation_respects_remaps() {
    let (mut composer, mut events) = new_test_composer();
    composer.command_center_enabled = true;
    composer.set_vim_enabled(/*enabled*/ true);
    let mut config = TuiKeymap::default();
    config.vim_normal.move_left = Some(KeybindingsSpec::One(KeybindingSpec("left".into())));
    config.vim_normal.move_right = Some(KeybindingsSpec::One(KeybindingSpec("right".into())));
    composer.set_keymap_bindings(&RuntimeKeymap::from_config(&config).unwrap());
    composer.handle_key_event(KeyCode::Char('h').into());
    assert!(events.try_recv().is_err());
    composer.handle_key_event(KeyCode::Left.into());
    assert_matches!(
        events.try_recv(),
        Ok(AppEvent::OpenAgentsOverviewFromKey(_))
    );
}

#[test]
fn vim_navigation_yields_to_shell_entry() {
    let (mut composer, _events) = new_test_composer();
    let mut config = TuiKeymap::default();
    config.vim_normal.move_left = Some(KeybindingsSpec::One(KeybindingSpec("!".into())));
    composer.set_keymap_bindings(&RuntimeKeymap::from_config(&config).unwrap());
    composer.command_center_enabled = true;
    composer.set_vim_enabled(/*enabled*/ true);
    composer.config.shell_commands_enabled = true;
    composer.handle_key_event(KeyCode::Char('!').into());
    assert!(composer.draft.is_bash_mode);
}

#[test]
fn vim_h_preserves_configured_composer_shortcut() {
    let (mut composer, mut events) = new_test_composer();
    let mut config = TuiKeymap::default();
    config.composer.toggle_shortcuts = Some(KeybindingsSpec::One(KeybindingSpec("h".into())));
    composer.set_keymap_bindings(&RuntimeKeymap::from_config(&config).unwrap());
    composer.command_center_enabled = true;
    composer.set_vim_enabled(/*enabled*/ true);
    composer.handle_key_event(KeyCode::Char('h').into());
    assert!(composer.shortcut_overlay_visible());
    assert!(events.try_recv().is_err());
}

#[test]
fn read_only_vim_navigation_preserves_arrow_and_motion_remaps() {
    for (editor_left, vim_left, expected) in [
        ("left", "h", [true, true]),
        ("ctrl-b", "h", [false, true]),
        ("left", "left", [true, false]),
        ("left", "f6", [true, false]),
    ] {
        let (mut composer, _events) = new_test_composer();
        let mut config = TuiKeymap::default();
        config.editor.move_left = Some(KeybindingsSpec::One(KeybindingSpec(editor_left.into())));
        config.editor.move_right = Some(KeybindingsSpec::One(KeybindingSpec("f6".into())));
        config.vim_normal.move_left = Some(KeybindingsSpec::One(KeybindingSpec(vim_left.into())));
        composer.set_keymap_bindings(&RuntimeKeymap::from_config(&config).unwrap());
        composer.set_vim_enabled(/*enabled*/ true);
        assert_eq!(
            composer.agents_navigation_key_available(KeyCode::F(6).into()),
            vim_left == "f6"
        );
        composer.handle_key_event(KeyCode::Char('i').into());
        composer.set_input_enabled(/*enabled*/ false, /*placeholder*/ None);
        assert!(!composer.agents_navigation_key_available(KeyCode::F(6).into()));
        assert!(!composer.agents_navigation_key_available(KeyEvent::new(
            KeyCode::Char('b'),
            KeyModifiers::CONTROL
        )));
        assert_eq!(
            [KeyCode::Left, KeyCode::Char('h')]
                .map(|key| composer.agents_navigation_key_available(key.into())),
            expected
        );
    }
}

#[test]
fn right_opens_outputs_only_from_an_empty_prompt() {
    let (mut composer, mut events) = new_test_composer();
    composer.insert_str("ab");
    composer.handle_key_event(KeyCode::Left.into());
    composer.handle_key_event(KeyCode::Right.into());
    composer.insert_str("!");
    assert_eq!(composer.current_text(), "ab!");
    assert!(events.try_recv().is_err());
    composer.clear_for_ctrl_c();
    for kind in [KeyEventKind::Repeat, KeyEventKind::Release] {
        composer.handle_key_event(KeyEvent::new_with_kind(
            KeyCode::Right,
            KeyModifiers::NONE,
            kind,
        ));
    }
    assert!(events.try_recv().is_err());
    composer.handle_key_event(KeyCode::Right.into());
    assert_matches!(events.try_recv(), Ok(AppEvent::OpenOutputs));
}

#[test]
fn right_outputs_respects_attachments_and_editor_and_vim_remaps() {
    let (mut composer, mut events) = new_test_composer();
    composer.set_remote_image_urls(vec!["https://example.com/image.png".into()]);
    composer.handle_key_event(KeyCode::Right.into());
    assert!(events.try_recv().is_err());

    use codex_config::types::KeybindingSpec;
    use codex_config::types::KeybindingsSpec;
    use codex_config::types::TuiKeymap;

    for vim in [false, true] {
        let (mut composer, mut events) = new_test_composer();
        let mut config = TuiKeymap::default();
        if vim {
            config.vim_normal.move_right =
                Some(KeybindingsSpec::One(KeybindingSpec("ctrl-f".into())));
        } else {
            config.editor.move_right = Some(KeybindingsSpec::One(KeybindingSpec("ctrl-f".into())));
        }
        composer.set_keymap_bindings(&RuntimeKeymap::from_config(&config).unwrap());
        composer.set_vim_enabled(vim);
        assert!(composer.footer_props().key_hints.outputs.is_none());
        composer.handle_key_event(KeyCode::Right.into());
        assert!(events.try_recv().is_err());
    }
}

#[test]
fn right_dismisses_shortcut_help_before_opening_outputs() {
    let (mut composer, mut events) = new_test_composer();
    composer.handle_key_event(KeyCode::Char('?').into());
    assert!(composer.shortcut_overlay_visible());
    composer.handle_key_event(KeyCode::Right.into());
    assert!(!composer.shortcut_overlay_visible());
    assert!(events.try_recv().is_err());
    composer.handle_key_event(KeyCode::Right.into());
    assert_matches!(events.try_recv(), Ok(AppEvent::OpenOutputs));
}

#[test]
fn outputs_hint_matches_navigation_availability() {
    let (mut composer, _events) = new_test_composer();
    assert!(composer.footer_props().key_hints.outputs.is_some());

    composer.insert_str("draft");
    assert!(composer.footer_props().key_hints.outputs.is_none());
    composer.clear_for_ctrl_c();

    composer.set_remote_image_urls(vec!["https://example.com/image.png".into()]);
    assert!(composer.footer_props().key_hints.outputs.is_none());
    composer.set_remote_image_urls(Vec::new());

    composer.handle_key_event(KeyCode::Char('?').into());
    assert!(composer.footer_props().key_hints.outputs.is_none());
    composer.handle_key_event(KeyCode::Right.into());
    assert!(!composer.shortcut_overlay_visible());

    let config: codex_config::types::TuiKeymap =
        toml::from_str("[editor]\nmove_right = 'ctrl-f'").unwrap();
    let runtime = crate::keymap::RuntimeKeymap::from_config(&config).unwrap();
    composer.set_keymap_bindings(&runtime);
    assert!(composer.footer_props().key_hints.outputs.is_none());
}

#[test]
fn rendered_hints_order_outputs_between_agents_and_shortcuts() {
    let (mut composer, _events) = new_test_composer();
    composer.command_center_enabled = true;
    let wide = rendered_rows(&composer, /*width*/ 80, /*height*/ 6).join("\n");
    assert!(wide.contains("← for agents · → for outputs · ? for shortcuts"));

    let narrow = rendered_rows(&composer, /*width*/ 40, /*height*/ 6).join("\n");
    assert!(narrow.contains("← for agents"), "{narrow}");
    assert!(!narrow.contains("for outputs"));
    assert!(!narrow.contains("for shortcuts"));

    composer.insert_str("draft");
    let draft = rendered_rows(&composer, /*width*/ 80, /*height*/ 6).join("\n");
    assert!(!draft.contains("for outputs"));

    composer.clear_for_ctrl_c();
    composer.set_remote_image_urls(vec!["https://example.com/image.png".into()]);
    let attachment = rendered_rows(&composer, /*width*/ 80, /*height*/ 6).join("\n");
    assert!(!attachment.contains("for outputs"));

    composer.set_remote_image_urls(Vec::new());
    composer.handle_key_event(KeyCode::Char('?').into());
    let help = rendered_rows(&composer, /*width*/ 80, /*height*/ 8).join("\n");
    assert!(!help.contains("for outputs"));
    composer.handle_key_event(KeyCode::Esc.into());

    let config: codex_config::types::TuiKeymap =
        toml::from_str("[editor]\nmove_right = 'ctrl-f'").unwrap();
    let runtime = crate::keymap::RuntimeKeymap::from_config(&config).unwrap();
    composer.set_keymap_bindings(&runtime);
    let remapped = rendered_rows(&composer, /*width*/ 80, /*height*/ 6).join("\n");
    assert!(!remapped.contains("for outputs"));
}
