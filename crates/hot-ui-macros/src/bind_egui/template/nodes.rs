// Recorded builders: the backend's `Node`. A node holds what egui needs to build the widget or
// container when it is shown (`ui.add(node)`, `node.ui(ui)`, `node.show(ui, |ui| ..)`), and
// each builder method records into it.
//
// A builder egui owns outright (`Button<'static>`, `Frame`, `Grid`, ...) is its own record: the
// node holds the egui value and a builder method is applied to it at once, so a wrong argument
// fails at the method's own line. A builder that borrows (`Slider<'a>` over `&mut f64`,
// `Checkbox<'a>`, `TextEdit<'a>`, `Window::open(&mut bool)`) cannot be held past the call, so
// its node holds the place it writes (`hot_ui::HotPlace`) and its builder calls as ops; showing
// it reads the place into a local, builds the egui widget over that local, replays the ops,
// shows it, and writes the place back when the local changed (`places.rs`, `windows.rs`).

/// An egui widget or container under construction.
pub struct EguiNode(pub ::std::boxed::Box<NodeKind>);

/// What a node builds.
pub enum NodeKind {
    /// `Button::new(..)`, `Button::selectable(..)`.
    Button(__egui::Button<'static>),
    /// `Label::new(..)`.
    Label(__egui::Label),
    /// `Separator::default()`.
    Separator(__egui::Separator),
    /// `Spinner::new()`.
    Spinner(__egui::Spinner),
    /// `ProgressBar::new(..)`.
    ProgressBar(__egui::ProgressBar),
    /// `Hyperlink::new(..)`.
    Hyperlink(__egui::Hyperlink),
    /// `Link::new(..)`.
    Link(__egui::Link),
    /// `RadioButton::new(..)`.
    RadioButton(__egui::RadioButton<'static>),
    /// `Frame::new()` and friends.
    Frame(__egui::Frame),
    /// `ScrollArea::vertical()` and friends.
    ScrollArea(__egui::ScrollArea),
    /// `CollapsingHeader::new(..)`.
    CollapsingHeader(__egui::CollapsingHeader<'static>),
    /// `Grid::new(..)`.
    Grid(__egui::Grid),
    /// `Checkbox::new(&mut on, ..)`.
    Checkbox(HotCheckbox),
    /// `Slider::new(&mut v, range)`.
    Slider(HotSlider),
    /// `DragValue::new(&mut v)`.
    DragValue(HotDragValue),
    /// `TextEdit::singleline(&mut s)`, `TextEdit::multiline(&mut s)`.
    TextEdit(HotTextEdit),
    /// `Window::new(..)`.
    Window(HotWindow),
    /// `Panel::left(..)` and the other sides.
    Panel(__egui::Panel),
    /// `CentralPanel::default()`.
    CentralPanel(__egui::CentralPanel),
    /// `Area::new(id)`.
    Area(__egui::Area),
    /// `Modal::new(id)`.
    Modal(__egui::Modal),
    /// `ComboBox::from_label(..)` and friends.
    ComboBox(__egui::ComboBox<'static>),
    /// `MenuBar::new()`.
    MenuBar(__egui::MenuBar),
    /// `Popup::menu(&response)` and friends.
    Popup(__egui::Popup<'static>),
    /// What a node holds while a builder method runs on it.
    Taken,
}

impl NodeKind {
    /// The type name in messages.
    pub fn type_name(&self) -> &'static str {
        match self {
            NodeKind::Button(_) => "Button",
            NodeKind::Label(_) => "Label",
            NodeKind::Separator(_) => "Separator",
            NodeKind::Spinner(_) => "Spinner",
            NodeKind::ProgressBar(_) => "ProgressBar",
            NodeKind::Hyperlink(_) => "Hyperlink",
            NodeKind::Link(_) => "Link",
            NodeKind::RadioButton(_) => "RadioButton",
            NodeKind::Frame(_) => "Frame",
            NodeKind::ScrollArea(_) => "ScrollArea",
            NodeKind::CollapsingHeader(_) => "CollapsingHeader",
            NodeKind::Grid(_) => "Grid",
            NodeKind::Checkbox(_) => "Checkbox",
            NodeKind::Slider(_) => "Slider",
            NodeKind::DragValue(_) => "DragValue",
            NodeKind::TextEdit(_) => "TextEdit",
            NodeKind::Window(_) => "Window",
            NodeKind::Panel(_) => "Panel",
            NodeKind::CentralPanel(_) => "CentralPanel",
            NodeKind::Area(_) => "Area",
            NodeKind::Modal(_) => "Modal",
            NodeKind::ComboBox(_) => "ComboBox",
            NodeKind::MenuBar(_) => "MenuBar",
            NodeKind::Popup(_) => "Popup",
            NodeKind::Taken => "a used builder",
        }
    }
}

impl EguiNode {
    /// A node building `kind`.
    pub fn new(kind: NodeKind) -> Self {
        EguiNode(::std::boxed::Box::new(kind))
    }

    /// The type name in messages.
    pub fn type_name(&self) -> &'static str {
        self.0.type_name()
    }
}

/// What a builder method did with a node.
pub enum NodeOut {
    /// It recorded into the node, which is this now.
    Node(NodeKind),
    /// It used the node up (showed it); this is the call's value.
    Value(hot_ui::RtVal<EguiBackend>),
}

/// The message of a method `kind` does not have.
pub fn hot_unknown_node_method(method: &str, type_name: &str) -> ::std::string::String {
    format!("unknown method `.{method}()` on {type_name}")
}

/// Calls builder method `m` (named `method`) on `node`: the widget kinds in `widgets.rs`, the
/// container kinds in `containers.rs`.
pub fn hot_node_call(
    node: &mut EguiNode,
    m: NodeM,
    method: &str,
    args: &mut hot_ui::Args<'_, EguiBackend>,
    ctx: &mut hot_ui::Ctx<'_, EguiBackend>,
) -> ::std::result::Result<hot_ui::NodeCall<EguiBackend>, ::std::string::String> {
    hot_guarded(ctx, method, |ctx| hot_node_call_unguarded(node, m, method, args, ctx))
}

fn hot_node_call_unguarded(
    node: &mut EguiNode,
    m: NodeM,
    method: &str,
    args: &mut hot_ui::Args<'_, EguiBackend>,
    ctx: &mut hot_ui::Ctx<'_, EguiBackend>,
) -> ::std::result::Result<hot_ui::NodeCall<EguiBackend>, ::std::string::String> {
    if let ::std::option::Option::Some(want) = hot_node_arity(m) {
        if args.len() != want {
            return ::std::result::Result::Err(format!(
                "`.{method}()` takes {want} argument(s), got {}",
                args.len()
            ));
        }
    }
    let kind = ::std::mem::replace(&mut *node.0, NodeKind::Taken);
    let out = match kind {
        k @ (NodeKind::Frame(_)
        | NodeKind::ScrollArea(_)
        | NodeKind::CollapsingHeader(_)
        | NodeKind::Grid(_)) => hot_container_call(k, m, method, args, ctx),
        k @ (NodeKind::Checkbox(_)
        | NodeKind::Slider(_)
        | NodeKind::DragValue(_)
        | NodeKind::TextEdit(_)) => hot_place_widget_call(k, m, method, args, ctx),
        k @ (NodeKind::Window(_)
        | NodeKind::Panel(_)
        | NodeKind::CentralPanel(_)
        | NodeKind::Area(_)
        | NodeKind::Modal(_)
        | NodeKind::ComboBox(_)
        | NodeKind::MenuBar(_)
        | NodeKind::Popup(_)) => hot_window_call(k, m, method, args, ctx),
        NodeKind::Taken => {
            ::std::result::Result::Err(format!("`.{method}()` on a builder that was already used"))
        }
        k => hot_widget_call(k, m, method, args, ctx),
    }?;
    match out {
        NodeOut::Node(k) => {
            *node.0 = k;
            ::std::result::Result::Ok(hot_ui::NodeCall::Applied)
        }
        NodeOut::Value(v) => ::std::result::Result::Ok(hot_ui::NodeCall::Value(v)),
    }
}

/// How many arguments builder method `m` takes when that is the same on every node that has
/// it; `None` when it differs by node (`.show(ui, |ui| ..)` and `.show(|ui| ..)`), which the
/// node's own arm checks.
pub fn hot_node_arity(m: NodeM) -> ::std::option::Option<usize> {
    ::std::option::Option::Some(match m {
        NodeM::Show
        | NodeM::Ui
        | NodeM::Anchor
        | NodeM::ShowInside
        | NodeM::ShowCollapsible
        | NodeM::ShowUi
        | NodeM::ShowIndex => return ::std::option::Option::None,
        NodeM::ShowRows => 4,
        NodeM::ShowUnindented => 2,
        NodeM::Wrap
        | NodeM::Truncate
        | NodeM::Small
        | NodeM::Extend
        | NodeM::Horizontal
        | NodeM::Vertical
        | NodeM::ShowPercentage
        | NodeM::Integer
        | NodeM::CodeEditor
        | NodeM::AutoSized
        | NodeM::AtPointer => 0,
        _ => 1,
    })
}

/// How a widget is added to a `Ui`.
#[derive(Clone, Copy)]
pub enum HotAdd {
    /// `ui.add(w)`.
    Add,
    /// `w.ui(ui)`.
    Ui,
    /// `ui.add_sized(size, w)`.
    Sized(__egui::Vec2),
    /// `ui.add_enabled(enabled, w)`.
    Enabled(bool),
    /// `ui.add_visible(visible, w)`.
    Visible(bool),
}

impl HotAdd {
    /// Adds `w` to `ui` this way.
    pub fn add(self, ui: &mut __egui::Ui, w: impl __egui::Widget) -> __egui::Response {
        match self {
            HotAdd::Add => ui.add(w),
            HotAdd::Ui => w.ui(ui),
            HotAdd::Sized(size) => ui.add_sized(size, w),
            HotAdd::Enabled(on) => ui.add_enabled(on, w),
            HotAdd::Visible(on) => ui.add_visible(on, w),
        }
    }
}
