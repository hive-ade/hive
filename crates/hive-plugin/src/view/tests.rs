use super::*;

fn item(parent: Option<u32>, node: Item) -> ViewItem {
    ViewItem { parent, node }
}

#[test]
fn a_tree_is_flattened_each_node_after_its_parent() {
    let view = View::new()
        .with(text("top"))
        .with(section(
            "Containers",
            [
                list([Row::new("web"), Row::new("db")]),
                section("Inner", [markdown("**m**")]),
                empty("none"),
            ],
        ))
        .with(Button::new("Go", "go"));
    let items = view.into_items();
    let expected = vec![
        item(None, Item::Text("top".into())),
        item(None, Item::Section("Containers".into())),
        item(Some(1), Item::List),
        item(Some(2), Item::Row(Row::new("web"))),
        item(Some(2), Item::Row(Row::new("db"))),
        item(Some(1), Item::Section("Inner".into())),
        item(Some(5), Item::Markdown("**m**".into())),
        item(Some(1), Item::Empty("none".into())),
        item(None, Item::Button(Button::new("Go", "go"))),
    ];
    assert_eq!(items, expected);
}

#[test]
fn every_node_reaches_its_item() {
    let table = Table::new(["Name", "State"]).row(["web", "running"]);
    let progress = Progress::percent("Pulling", 40);
    let view: View = [
        Node::from(Row::new("row")),
        Node::from(table.clone()),
        text("text"),
        markdown("md"),
        Node::from(Button::new("B", "b").danger()),
        empty("empty"),
        Node::from(progress.clone()),
        list([]),
        section("s", Vec::<Node>::new()),
    ]
    .into_iter()
    .collect();
    let nodes: Vec<Item> = view
        .into_items()
        .into_iter()
        .map(|item| item.node)
        .collect();
    let button = Button::new("B", "b").danger();
    let expected = vec![
        Item::Row(Row::new("row")),
        Item::Table(table),
        Item::Text("text".into()),
        Item::Markdown("md".into()),
        Item::Button(button),
        Item::Empty("empty".into()),
        Item::Progress(progress),
        Item::List,
        Item::Section("s".into()),
    ];
    assert_eq!(nodes, expected);
}

#[test]
fn an_empty_view_has_no_items() {
    assert_eq!(View::new(), View::default());
    assert!(View::new().into_items().is_empty());
}

#[test]
fn a_row_is_built_field_by_field() {
    let row = Row::new("web")
        .detail("nginx")
        .icon("box")
        .badge("2")
        .state("state.working")
        .action("restart", "Restart")
        .action("stop", "Stop");
    let expected = Row {
        label: "web".into(),
        detail: Some("nginx".into()),
        icon: Some("box".into()),
        badge: Some("2".into()),
        state: Some("state.working".into()),
        actions: vec![
            RowAction {
                id: "restart".into(),
                label: "Restart".into(),
            },
            RowAction {
                id: "stop".into(),
                label: "Stop".into(),
            },
        ],
    };
    assert_eq!(row, expected);
    let bare = Row::new("db");
    assert_eq!(
        (bare.detail, bare.icon, bare.badge, bare.state),
        (None, None, None, None)
    );
    assert!(bare.actions.is_empty());
}

#[test]
fn a_table_has_its_columns_and_rows_in_order() {
    let table = Table::new(["A", "B"]).row(["1", "2"]).row(["3", "4"]);
    assert_eq!(table.columns, ["A", "B"]);
    assert_eq!(table.rows, [["1", "2"], ["3", "4"]]);
    assert!(Table::new(["A"]).rows.is_empty());
}

#[test]
fn a_button_is_plain_unless_said() {
    let style = |button: Button| button.style;
    assert_eq!(style(Button::new("Go", "go")), ButtonStyle::Normal);
    assert_eq!(
        style(Button::new("Go", "go").primary()),
        ButtonStyle::Primary
    );
    assert_eq!(style(Button::new("Go", "go").danger()), ButtonStyle::Danger);
    let button = Button::new("Go", "go");
    assert_eq!(
        (button.label.as_str(), button.action.as_str()),
        ("Go", "go")
    );
}

#[test]
fn progress_is_a_percentage_or_busy() {
    let done = Progress::percent("Pulling", 40);
    assert_eq!((done.label.as_str(), done.value), ("Pulling", Some(40)));
    let busy = Progress::busy("Starting");
    assert_eq!((busy.label.as_str(), busy.value), ("Starting", None));
}

#[test]
fn a_status_item_is_built_field_by_field() {
    let status = Status::new("3 running")
        .icon("box")
        .tooltip("Compose containers")
        .state("state.working")
        .command("restart");
    let expected = Status {
        text: "3 running".into(),
        icon: Some("box".into()),
        tooltip: Some("Compose containers".into()),
        state: Some("state.working".into()),
        command: Some("restart".into()),
    };
    assert_eq!(status, expected);
    let bare = Status::new("idle");
    assert_eq!(
        (bare.icon, bare.tooltip, bare.state, bare.command),
        (None, None, None, None)
    );
}
