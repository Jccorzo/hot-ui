// The name tables of the egui bridge: every method, function and constant it answers, each an
// enum variant with its Rust name. `known_methods` and `known_fns` are read from these tables,
// so a name is known exactly when it has a variant here.
//
// To add a name, add a `Variant = "name"` line to the table of its kind (the order is free) and
// handle the variant where that kind is dispatched (see each table's comment).

/// The hasher of the name tables: an Fx-style multiply-rotate over 8-byte words, much cheaper
/// than SipHash for short keys. The tables are built from constants, so it needs no seed.
#[derive(Default, Clone, Copy)]
pub struct NameHasher(u64);

impl ::std::hash::Hasher for NameHasher {
    fn write(&mut self, bytes: &[u8]) {
        const K: u64 = 0x51_7c_c1_b7_27_22_0a_95;
        let mut chunks = bytes.chunks_exact(8);
        for c in &mut chunks {
            let mut w = [0u8; 8];
            w.copy_from_slice(c);
            self.0 = (self.0.rotate_left(5) ^ u64::from_le_bytes(w)).wrapping_mul(K);
        }
        for b in chunks.remainder() {
            self.0 = (self.0.rotate_left(5) ^ u64::from(*b)).wrapping_mul(K);
        }
    }

    fn write_u8(&mut self, i: u8) {
        self.write(&[i]);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

/// A map keyed by names, hashed with [`NameHasher`].
pub type NameMap<K, V> =
    ::std::collections::HashMap<K, V, ::std::hash::BuildHasherDefault<NameHasher>>;

/// Declares a name table: a `#[repr(u32)]` enum whose discriminant is its id, with `NAMES`,
/// `from_id` and a hashed `lookup` by name.
macro_rules! hot_egui_names {
    ($(#[$meta:meta])* pub enum $Enum:ident { $($Var:ident = $name:literal),* $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
        #[repr(u32)]
        pub enum $Enum {
            $($Var),*
        }

        impl $Enum {
            /// Every variant, in id order.
            pub const ALL: &'static [$Enum] = &[$($Enum::$Var),*];
            /// Every name, in id order.
            pub const NAMES: &'static [&'static str] = &[$($name),*];

            /// The name as Rust code writes it.
            pub fn name(self) -> &'static str {
                Self::NAMES[self as usize]
            }

            /// The variant whose id is `id`.
            pub fn from_id(id: u32) -> ::std::option::Option<Self> {
                Self::ALL.get(id as usize).copied()
            }

            /// The variant named `name` (one hash lookup).
            pub fn lookup(name: &str) -> ::std::option::Option<Self> {
                static MAP: ::std::sync::LazyLock<NameMap<&'static str, $Enum>> =
                    ::std::sync::LazyLock::new(|| {
                        $Enum::NAMES
                            .iter()
                            .copied()
                            .zip($Enum::ALL.iter().copied())
                            .collect()
                    });
                MAP.get(name).copied()
            }
        }
    };
}

/// Splits a table name `Type::item` into its two parts (`("", item)` for a one-segment name).
fn split_path_name(name: &'static str) -> (&'static str, &'static str) {
    match name.rsplit_once("::") {
        ::std::option::Option::Some((ty, item)) => (ty, item),
        ::std::option::Option::None => ("", name),
    }
}

/// The entry of a `Type::item` table that `path` names: by its last two segments
/// (`egui::Button::new` is `Button::new`), or a one-segment entry by its last segment
/// (`egui::vec2` is `vec2`).
fn lookup_path_in<E: Copy>(
    map: &NameMap<(&'static str, &'static str), E>,
    path: &[::std::string::String],
) -> ::std::option::Option<E> {
    let n = path.len();
    let last = path.last()?.as_str();
    if n >= 2 {
        if let ::std::option::Option::Some(e) = map.get(&(path[n - 2].as_str(), last)) {
            return ::std::option::Option::Some(*e);
        }
    }
    map.get(&("", last)).copied()
}

hot_egui_names! {
    /// Methods of `ui` (`ui.label(..)`), dispatched in `ui_methods.rs` (`hot_ui_method`).
    pub enum UiM {
        Label = "label",
        Heading = "heading",
        Strong = "strong",
        Weak = "weak",
        Small = "small",
        Monospace = "monospace",
        Code = "code",
        ColoredLabel = "colored_label",
        Hyperlink = "hyperlink",
        HyperlinkTo = "hyperlink_to",
        Link = "link",
        Button = "button",
        SmallButton = "small_button",
        SelectableLabel = "selectable_label",
        Radio = "radio",
        Separator = "separator",
        Spinner = "spinner",
        AddSpace = "add_space",
        EndRow = "end_row",
        SetRowHeight = "set_row_height",
        Horizontal = "horizontal",
        HorizontalWrapped = "horizontal_wrapped",
        HorizontalCentered = "horizontal_centered",
        HorizontalTop = "horizontal_top",
        Vertical = "vertical",
        VerticalCentered = "vertical_centered",
        VerticalCenteredJustified = "vertical_centered_justified",
        CenteredAndJustified = "centered_and_justified",
        Group = "group",
        Scope = "scope",
        Indent = "indent",
        Collapsing = "collapsing",
        WithLayout = "with_layout",
        PushId = "push_id",
        AddEnabledUi = "add_enabled_ui",
        MenuButton = "menu_button",
        Add = "add",
        AddSized = "add_sized",
        AddEnabled = "add_enabled",
        AddVisible = "add_visible",
        SetMinWidth = "set_min_width",
        SetMaxWidth = "set_max_width",
        SetWidth = "set_width",
        SetMinHeight = "set_min_height",
        SetMaxHeight = "set_max_height",
        SetHeight = "set_height",
        SetMinSize = "set_min_size",
        SetMaxSize = "set_max_size",
        TakeAvailableWidth = "take_available_width",
        TakeAvailableHeight = "take_available_height",
        TakeAvailableSpace = "take_available_space",
        ShrinkWidthToCurrent = "shrink_width_to_current",
        ShrinkHeightToCurrent = "shrink_height_to_current",
        Disable = "disable",
        SetInvisible = "set_invisible",
        SetOpacity = "set_opacity",
        MultiplyOpacity = "multiply_opacity",
        Opacity = "opacity",
        IsEnabled = "is_enabled",
        IsVisible = "is_visible",
        IsSizingPass = "is_sizing_pass",
        AvailableWidth = "available_width",
        AvailableHeight = "available_height",
        AvailableSize = "available_size",
        AvailableSizeBeforeWrap = "available_size_before_wrap",
        MinRect = "min_rect",
        MaxRect = "max_rect",
        MinSize = "min_size",
        PixelsPerPoint = "pixels_per_point",
        Ctx = "ctx",
        Visuals = "visuals",
        Style = "style",
        Id = "id",
        ScopeId = "scope_id",
        MakePersistentId = "make_persistent_id",
        AllocateSpace = "allocate_space",
        AllocateExactSize = "allocate_exact_size",
        AllocateResponse = "allocate_response",
        TextStyleHeight = "text_style_height",
        Close = "close",
        // Writing through `&mut` (`places.rs`).
        Checkbox = "checkbox",
        ToggleValue = "toggle_value",
        RadioValue = "radio_value",
        SelectableValue = "selectable_value",
        TextEditSingleline = "text_edit_singleline",
        TextEditMultiline = "text_edit_multiline",
        CodeEditor = "code_editor",
        DragAngle = "drag_angle",
        DragAngleTau = "drag_angle_tau",
        ColorEditButtonSrgba = "color_edit_button_srgba",
        ColorEditButtonSrgb = "color_edit_button_srgb",
        ColorEditButtonRgb = "color_edit_button_rgb",
        ColorEditButtonSrgbaPremultiplied = "color_edit_button_srgba_premultiplied",
        ColorEditButtonSrgbaUnmultiplied = "color_edit_button_srgba_unmultiplied",
        ColorEditButtonRgbaPremultiplied = "color_edit_button_rgba_premultiplied",
        ColorEditButtonRgbaUnmultiplied = "color_edit_button_rgba_unmultiplied",
    }
}

hot_egui_names! {
    /// Builder methods of recorded widgets and containers (`Button::new("x").small()`,
    /// `Frame::new().fill(..).show(ui, ..)`): one id per name, whatever the node, dispatched per
    /// node kind in `widgets.rs` and `containers.rs`. `UiBackend::method_id` hands these ids out.
    pub enum NodeM {
        // Showing a node.
        Ui = "ui",
        Show = "show",
        // Shared by several builders.
        Fill = "fill",
        Stroke = "stroke",
        CornerRadius = "corner_radius",
        Sense = "sense",
        WrapMode = "wrap_mode",
        Wrap = "wrap",
        Truncate = "truncate",
        Selected = "selected",
        Small = "small",
        Frame = "frame",
        FrameWhenInactive = "frame_when_inactive",
        MinSize = "min_size",
        ShortcutText = "shortcut_text",
        LeftText = "left_text",
        RightText = "right_text",
        Gap = "gap",
        Extend = "extend",
        Halign = "halign",
        Selectable = "selectable",
        ShowTooltipWhenElided = "show_tooltip_when_elided",
        Spacing = "spacing",
        Horizontal = "horizontal",
        Vertical = "vertical",
        Grow = "grow",
        Shrink = "shrink",
        Size = "size",
        Color = "color",
        DesiredWidth = "desired_width",
        DesiredHeight = "desired_height",
        Text = "text",
        ShowPercentage = "show_percentage",
        Animate = "animate",
        OpenInNewTab = "open_in_new_tab",
        // Containers.
        InnerMargin = "inner_margin",
        OuterMargin = "outer_margin",
        MultiplyWithOpacity = "multiply_with_opacity",
        MaxWidth = "max_width",
        MaxHeight = "max_height",
        MinScrolledWidth = "min_scrolled_width",
        MinScrolledHeight = "min_scrolled_height",
        IdSalt = "id_salt",
        AutoShrink = "auto_shrink",
        Hscroll = "hscroll",
        Vscroll = "vscroll",
        Animated = "animated",
        StickToRight = "stick_to_right",
        StickToBottom = "stick_to_bottom",
        VerticalScrollOffset = "vertical_scroll_offset",
        HorizontalScrollOffset = "horizontal_scroll_offset",
        DefaultOpen = "default_open",
        Open = "open",
        Enabled = "enabled",
        ShowBackground = "show_background",
        ShowUnindented = "show_unindented",
        NumColumns = "num_columns",
        Striped = "striped",
        MinColWidth = "min_col_width",
        MinRowHeight = "min_row_height",
        MaxColWidth = "max_col_width",
        StartRow = "start_row",
        // Borrowing widgets (`places.rs`).
        Indeterminate = "indeterminate",
        TextColor = "text_color",
        Orientation = "orientation",
        Clamping = "clamping",
        SmartAim = "smart_aim",
        StepBy = "step_by",
        TrailingFill = "trailing_fill",
        Logarithmic = "logarithmic",
        ShowValue = "show_value",
        DragValueSpeed = "drag_value_speed",
        Prefix = "prefix",
        Suffix = "suffix",
        MinDecimals = "min_decimals",
        MaxDecimals = "max_decimals",
        FixedDecimals = "fixed_decimals",
        Integer = "integer",
        UpdateWhileEditing = "update_while_editing",
        Speed = "speed",
        Range = "range",
        ClampExistingToRange = "clamp_existing_to_range",
        HintText = "hint_text",
        Password = "password",
        DesiredRows = "desired_rows",
        CharLimit = "char_limit",
        Interactive = "interactive",
        CodeEditor = "code_editor",
        Margin = "margin",
        BackgroundColor = "background_color",
        ClipText = "clip_text",
        LockFocus = "lock_focus",
        CursorAtEnd = "cursor_at_end",
        HorizontalAlign = "horizontal_align",
        // Windows, panels, areas, modals, combo boxes, menus and popups (`windows.rs`).
        Id = "id",
        Interactable = "interactable",
        Movable = "movable",
        Collapsible = "collapsible",
        Resizable = "resizable",
        TitleBar = "title_bar",
        DefaultPos = "default_pos",
        FixedPos = "fixed_pos",
        CurrentPos = "current_pos",
        DefaultSize = "default_size",
        FixedSize = "fixed_size",
        DefaultWidth = "default_width",
        DefaultHeight = "default_height",
        MinWidth = "min_width",
        MinHeight = "min_height",
        MaxSize = "max_size",
        Anchor = "anchor",
        Pivot = "pivot",
        Constrain = "constrain",
        Scroll = "scroll",
        AutoSized = "auto_sized",
        Order = "order",
        FadeIn = "fade_in",
        FadeOut = "fade_out",
        ShowInside = "show_inside",
        ShowCollapsible = "show_collapsible",
        ShowSeparatorLine = "show_separator_line",
        ExactSize = "exact_size",
        DragToOpen = "drag_to_open",
        BackdropColor = "backdrop_color",
        ShowUi = "show_ui",
        ShowIndex = "show_index",
        SelectedText = "selected_text",
        Width = "width",
        Height = "height",
        CloseBehavior = "close_behavior",
        AtPointer = "at_pointer",
        AtPosition = "at_position",
    }
}

hot_egui_names! {
    /// Methods of `egui::Response` (and of the bridge's `InnerResponse`, `CollapsingResponse`
    /// and `ScrollAreaOutput`), dispatched in `response.rs`.
    pub enum RespM {
        Clicked = "clicked",
        SecondaryClicked = "secondary_clicked",
        MiddleClicked = "middle_clicked",
        DoubleClicked = "double_clicked",
        TripleClicked = "triple_clicked",
        LongTouched = "long_touched",
        ClickedElsewhere = "clicked_elsewhere",
        Hovered = "hovered",
        ContainsPointer = "contains_pointer",
        Highlighted = "highlighted",
        HasFocus = "has_focus",
        GainedFocus = "gained_focus",
        LostFocus = "lost_focus",
        RequestFocus = "request_focus",
        SurrenderFocus = "surrender_focus",
        DragStarted = "drag_started",
        Dragged = "dragged",
        DragStopped = "drag_stopped",
        DragDelta = "drag_delta",
        IsPointerButtonDownOn = "is_pointer_button_down_on",
        Changed = "changed",
        MarkChanged = "mark_changed",
        Enabled = "enabled",
        Visible = "visible",
        HoverPos = "hover_pos",
        InteractPointerPos = "interact_pointer_pos",
        OnHoverText = "on_hover_text",
        OnHoverTextAtPointer = "on_hover_text_at_pointer",
        OnDisabledHoverText = "on_disabled_hover_text",
        OnHoverUi = "on_hover_ui",
        OnDisabledHoverUi = "on_disabled_hover_ui",
        OnHoverUiAtPointer = "on_hover_ui_at_pointer",
        OnHoverCursor = "on_hover_cursor",
        Highlight = "highlight",
        IsTooltipOpen = "is_tooltip_open",
        ContextMenu = "context_menu",
        ContextMenuOpened = "context_menu_opened",
        Interact = "interact",
        Union = "union",
        ScrollToMe = "scroll_to_me",
        // `CollapsingResponse`.
        FullyOpen = "fully_open",
        FullyClosed = "fully_closed",
        // `ModalResponse`.
        ShouldClose = "should_close",
    }
}

hot_egui_names! {
    /// Methods of the value types (`RichText`, `Color32`, `Vec2`, `Rect`, `Layout`, `Context`,
    /// ...), dispatched per type in `values.rs`.
    pub enum ValM {
        // RichText
        Size = "size",
        ExtraLetterSpacing = "extra_letter_spacing",
        LineHeight = "line_height",
        Family = "family",
        Font = "font",
        TextStyle = "text_style",
        Heading = "heading",
        Monospace = "monospace",
        Code = "code",
        Strong = "strong",
        Weak = "weak",
        Underline = "underline",
        Strikethrough = "strikethrough",
        Italics = "italics",
        Small = "small",
        SmallRaised = "small_raised",
        Raised = "raised",
        BackgroundColor = "background_color",
        Color = "color",
        Text = "text",
        IsEmpty = "is_empty",
        // Color32
        R = "r",
        G = "g",
        B = "b",
        A = "a",
        GammaMultiply = "gamma_multiply",
        LinearMultiply = "linear_multiply",
        ToOpaque = "to_opaque",
        Additive = "additive",
        IsOpaque = "is_opaque",
        LerpToGamma = "lerp_to_gamma",
        Blend = "blend",
        Intensity = "intensity",
        // Vec2 / Pos2 / Rect
        Length = "length",
        LengthSq = "length_sq",
        Normalized = "normalized",
        Rot90 = "rot90",
        MinElem = "min_elem",
        MaxElem = "max_elem",
        Abs = "abs",
        Floor = "floor",
        Round = "round",
        Ceil = "ceil",
        ToVec2 = "to_vec2",
        ToPos2 = "to_pos2",
        Distance = "distance",
        Width = "width",
        Height = "height",
        Center = "center",
        Contains = "contains",
        Expand = "expand",
        Shrink = "shrink",
        Translate = "translate",
        Area = "area",
        LeftTop = "left_top",
        RightBottom = "right_bottom",
        // Layout
        WithMainWrap = "with_main_wrap",
        WithMainAlign = "with_main_align",
        WithCrossAlign = "with_cross_align",
        WithMainJustify = "with_main_justify",
        WithCrossJustify = "with_cross_justify",
        IsHorizontal = "is_horizontal",
        IsVertical = "is_vertical",
        // Align
        Flip = "flip",
        ToFactor = "to_factor",
        // Id
        With = "with",
        Value = "value",
        // Sense
        Union = "union",
        Interactive = "interactive",
        // Context
        RequestRepaint = "request_repaint",
        Time = "time",
        PixelsPerPoint = "pixels_per_point",
        IsPointerOverEgui = "is_pointer_over_egui",
        ContentRect = "content_rect",
        CumulativePassNr = "cumulative_pass_nr",
        // Shared
        Clone = "clone",
        Into = "into",
        ToString = "to_string",
    }
}

hot_egui_names! {
    /// Functions guest code calls by path (`Button::new`, `Color32::from_rgb`, `vec2`): a
    /// `Type::item` name is found by the last two segments of the path, a one-segment name by
    /// the last. Dispatched in `widgets.rs` and `containers.rs` (constructors of nodes), then
    /// `values.rs` (everything else).
    pub enum FnM {
        // Widgets
        ButtonNew = "Button::new",
        ButtonSelectable = "Button::selectable",
        LabelNew = "Label::new",
        SeparatorDefault = "Separator::default",
        SpinnerNew = "Spinner::new",
        SpinnerDefault = "Spinner::default",
        ProgressBarNew = "ProgressBar::new",
        HyperlinkNew = "Hyperlink::new",
        HyperlinkFromLabelAndUrl = "Hyperlink::from_label_and_url",
        LinkNew = "Link::new",
        RadioButtonNew = "RadioButton::new",
        // Borrowing widgets (`places.rs`)
        CheckboxNew = "Checkbox::new",
        CheckboxWithoutText = "Checkbox::without_text",
        SliderNew = "Slider::new",
        DragValueNew = "DragValue::new",
        TextEditSingleline = "TextEdit::singleline",
        TextEditMultiline = "TextEdit::multiline",
        // Windows and friends (`windows.rs`)
        WindowNew = "Window::new",
        PanelLeft = "Panel::left",
        PanelRight = "Panel::right",
        PanelTop = "Panel::top",
        PanelBottom = "Panel::bottom",
        CentralPanelDefault = "CentralPanel::default",
        CentralPanelNoFrame = "CentralPanel::no_frame",
        CentralPanelDefaultMargins = "CentralPanel::default_margins",
        AreaNew = "Area::new",
        ModalNew = "Modal::new",
        ComboBoxFromLabel = "ComboBox::from_label",
        ComboBoxFromIdSalt = "ComboBox::from_id_salt",
        ComboBoxNew = "ComboBox::new",
        MenuBarNew = "MenuBar::new",
        MenuBarDefault = "MenuBar::default",
        PopupFromResponse = "Popup::from_response",
        PopupMenu = "Popup::menu",
        PopupContextMenu = "Popup::context_menu",
        // Containers
        FrameNew = "Frame::new",
        FrameDefault = "Frame::default",
        FrameGroup = "Frame::group",
        FrameCanvas = "Frame::canvas",
        FrameDarkCanvas = "Frame::dark_canvas",
        FrameWindow = "Frame::window",
        FrameMenu = "Frame::menu",
        FramePopup = "Frame::popup",
        FrameCentralPanel = "Frame::central_panel",
        FrameSideTopPanel = "Frame::side_top_panel",
        ScrollAreaVertical = "ScrollArea::vertical",
        ScrollAreaHorizontal = "ScrollArea::horizontal",
        ScrollAreaBoth = "ScrollArea::both",
        ScrollAreaNeither = "ScrollArea::neither",
        ScrollAreaNew = "ScrollArea::new",
        CollapsingHeaderNew = "CollapsingHeader::new",
        GridNew = "Grid::new",
        // Keyed state (`state.rs`)
        HotState = "hot_state",
        SetHotState = "set_hot_state",
        // Values
        RichTextNew = "RichText::new",
        WidgetTextFrom = "WidgetText::from",
        Color32FromRgb = "Color32::from_rgb",
        Color32FromRgba = "Color32::from_rgba_unmultiplied",
        Color32FromRgbaPremultiplied = "Color32::from_rgba_premultiplied",
        Color32FromGray = "Color32::from_gray",
        Color32FromBlackAlpha = "Color32::from_black_alpha",
        Color32FromWhiteAlpha = "Color32::from_white_alpha",
        Color32FromHex = "Color32::from_hex",
        Vec2New = "Vec2::new",
        Vec2Splat = "Vec2::splat",
        Vec2Fn = "vec2",
        Pos2New = "Pos2::new",
        Pos2Fn = "pos2",
        RectFromMinMax = "Rect::from_min_max",
        RectFromMinSize = "Rect::from_min_size",
        RectFromCenterSize = "Rect::from_center_size",
        StrokeNew = "Stroke::new",
        MarginSame = "Margin::same",
        MarginSymmetric = "Margin::symmetric",
        CornerRadiusSame = "CornerRadius::same",
        LayoutLeftToRight = "Layout::left_to_right",
        LayoutRightToLeft = "Layout::right_to_left",
        LayoutTopDown = "Layout::top_down",
        LayoutTopDownJustified = "Layout::top_down_justified",
        LayoutBottomUp = "Layout::bottom_up",
        LayoutCenteredAndJustified = "Layout::centered_and_justified",
        SenseHover = "Sense::hover",
        SenseClick = "Sense::click",
        SenseDrag = "Sense::drag",
        SenseClickAndDrag = "Sense::click_and_drag",
        IdNew = "Id::new",
        FontIdNew = "FontId::new",
        FontIdProportional = "FontId::proportional",
        FontIdMonospace = "FontId::monospace",
    }
}

hot_egui_names! {
    /// Constants and unit variants guest code reads by path (`Color32::RED`, `Align::Center`),
    /// found as `FnM` is. Answered in `values.rs` (`hot_path_value`).
    pub enum PathM {
        Color32Transparent = "Color32::TRANSPARENT",
        Color32Black = "Color32::BLACK",
        Color32DarkGray = "Color32::DARK_GRAY",
        Color32Gray = "Color32::GRAY",
        Color32LightGray = "Color32::LIGHT_GRAY",
        Color32White = "Color32::WHITE",
        Color32Brown = "Color32::BROWN",
        Color32DarkRed = "Color32::DARK_RED",
        Color32Red = "Color32::RED",
        Color32LightRed = "Color32::LIGHT_RED",
        Color32Cyan = "Color32::CYAN",
        Color32Magenta = "Color32::MAGENTA",
        Color32Yellow = "Color32::YELLOW",
        Color32Orange = "Color32::ORANGE",
        Color32LightYellow = "Color32::LIGHT_YELLOW",
        Color32Khaki = "Color32::KHAKI",
        Color32DarkGreen = "Color32::DARK_GREEN",
        Color32Green = "Color32::GREEN",
        Color32LightGreen = "Color32::LIGHT_GREEN",
        Color32DarkBlue = "Color32::DARK_BLUE",
        Color32Blue = "Color32::BLUE",
        Color32LightBlue = "Color32::LIGHT_BLUE",
        Color32Purple = "Color32::PURPLE",
        Color32Gold = "Color32::GOLD",
        Color32DebugColor = "Color32::DEBUG_COLOR",
        Color32Placeholder = "Color32::PLACEHOLDER",
        AlignMin = "Align::Min",
        AlignCenter = "Align::Center",
        AlignMax = "Align::Max",
        AlignLeft = "Align::LEFT",
        AlignRight = "Align::RIGHT",
        AlignTop = "Align::TOP",
        AlignBottom = "Align::BOTTOM",
        DirectionLeftToRight = "Direction::LeftToRight",
        DirectionRightToLeft = "Direction::RightToLeft",
        DirectionTopDown = "Direction::TopDown",
        DirectionBottomUp = "Direction::BottomUp",
        TextStyleSmall = "TextStyle::Small",
        TextStyleBody = "TextStyle::Body",
        TextStyleMonospace = "TextStyle::Monospace",
        TextStyleButton = "TextStyle::Button",
        TextStyleHeading = "TextStyle::Heading",
        FontFamilyProportional = "FontFamily::Proportional",
        FontFamilyMonospace = "FontFamily::Monospace",
        TextWrapModeExtend = "TextWrapMode::Extend",
        TextWrapModeWrap = "TextWrapMode::Wrap",
        TextWrapModeTruncate = "TextWrapMode::Truncate",
        Vec2Zero = "Vec2::ZERO",
        Vec2X = "Vec2::X",
        Vec2Y = "Vec2::Y",
        Vec2Infinity = "Vec2::INFINITY",
        Pos2Zero = "Pos2::ZERO",
        RectNothing = "Rect::NOTHING",
        RectEverything = "Rect::EVERYTHING",
        StrokeNone = "Stroke::NONE",
        MarginZero = "Margin::ZERO",
        CornerRadiusZero = "CornerRadius::ZERO",
        SenseHover = "Sense::HOVER",
        SenseClick = "Sense::CLICK",
        SenseDrag = "Sense::DRAG",
        CursorIconDefault = "CursorIcon::Default",
        CursorIconPointingHand = "CursorIcon::PointingHand",
        CursorIconText = "CursorIcon::Text",
        CursorIconGrab = "CursorIcon::Grab",
        CursorIconGrabbing = "CursorIcon::Grabbing",
        CursorIconNotAllowed = "CursorIcon::NotAllowed",
        CursorIconHelp = "CursorIcon::Help",
        CursorIconWait = "CursorIcon::Wait",
        CursorIconMove = "CursorIcon::Move",
        SliderClampingNever = "SliderClamping::Never",
        SliderClampingEdits = "SliderClamping::Edits",
        SliderClampingAlways = "SliderClamping::Always",
        SliderOrientationHorizontal = "SliderOrientation::Horizontal",
        SliderOrientationVertical = "SliderOrientation::Vertical",
        OrderBackground = "Order::Background",
        OrderMiddle = "Order::Middle",
        OrderForeground = "Order::Foreground",
        OrderTooltip = "Order::Tooltip",
        OrderDebug = "Order::Debug",
        PopupCloseBehaviorCloseOnClick = "PopupCloseBehavior::CloseOnClick",
        PopupCloseBehaviorCloseOnClickOutside = "PopupCloseBehavior::CloseOnClickOutside",
        PopupCloseBehaviorIgnoreClicks = "PopupCloseBehavior::IgnoreClicks",
        Align2LeftTop = "Align2::LEFT_TOP",
        Align2CenterTop = "Align2::CENTER_TOP",
        Align2RightTop = "Align2::RIGHT_TOP",
        Align2LeftCenter = "Align2::LEFT_CENTER",
        Align2CenterCenter = "Align2::CENTER_CENTER",
        Align2RightCenter = "Align2::RIGHT_CENTER",
        Align2LeftBottom = "Align2::LEFT_BOTTOM",
        Align2CenterBottom = "Align2::CENTER_BOTTOM",
        Align2RightBottom = "Align2::RIGHT_BOTTOM",
    }
}

impl FnM {
    /// The function `path` names (see the table).
    pub fn lookup_path(path: &[::std::string::String]) -> ::std::option::Option<Self> {
        static MAP: ::std::sync::LazyLock<NameMap<(&'static str, &'static str), FnM>> =
            ::std::sync::LazyLock::new(|| {
                FnM::NAMES
                    .iter()
                    .map(|n| split_path_name(n))
                    .zip(FnM::ALL.iter().copied())
                    .collect()
            });
        lookup_path_in(&MAP, path)
    }
}

impl PathM {
    /// The constant `path` names (see the table).
    pub fn lookup_path(path: &[::std::string::String]) -> ::std::option::Option<Self> {
        static MAP: ::std::sync::LazyLock<NameMap<(&'static str, &'static str), PathM>> =
            ::std::sync::LazyLock::new(|| {
                PathM::NAMES
                    .iter()
                    .map(|n| split_path_name(n))
                    .zip(PathM::ALL.iter().copied())
                    .collect()
            });
        lookup_path_in(&MAP, path)
    }
}

/// Every method name the bridge answers, for `UiBackend::known_methods`.
pub fn hot_egui_known_methods() -> ::std::vec::Vec<&'static str> {
    let mut names = ::std::vec::Vec::with_capacity(
        UiM::NAMES.len() + NodeM::NAMES.len() + RespM::NAMES.len() + ValM::NAMES.len(),
    );
    for table in [UiM::NAMES, NodeM::NAMES, RespM::NAMES, ValM::NAMES] {
        for n in table {
            if !names.contains(n) {
                names.push(*n);
            }
        }
    }
    names
}

/// Every function path the bridge answers, for `UiBackend::known_fns`: each as the table
/// names it (`Button::new`) and under `egui::` (`egui::Button::new`), since a "did you mean"
/// hint compares the path as written.
pub fn hot_egui_known_fns() -> ::std::vec::Vec<&'static str> {
    static PREFIXED: ::std::sync::LazyLock<::std::vec::Vec<::std::string::String>> =
        ::std::sync::LazyLock::new(|| FnM::NAMES.iter().map(|n| format!("egui::{n}")).collect());
    let mut names = FnM::NAMES.to_vec();
    names.extend(PREFIXED.iter().map(::std::string::String::as_str));
    names
}
