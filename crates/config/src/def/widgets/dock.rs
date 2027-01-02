use cosmic_text::{Color, FamilyOwned};
use knus::{Decode, DecodeScalar};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer};
use util::color::parse_color;

use crate::def::shared::{
    color_translate, deserialize_family_owned, dt_family_owned, option_color_translate,
    parse_family_owned, schema_color, schema_family_owned, schema_optional_color, Curve,
    NumMargins,
};
use crate::def::util::parse_optional_color;

use super::boxed::{Align, BoxedWidget};

/// Resolved insets in logical pixels.
///
/// The dock style uses one value per side so detailed configurations can keep
/// asymmetric padding while simple configurations use [`DockInsets::uniform`].
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct DockInsets {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
}

impl DockInsets {
    pub const ZERO: Self = Self {
        left: 0.0,
        right: 0.0,
        top: 0.0,
        bottom: 0.0,
    };

    pub fn uniform(value: f64) -> Self {
        Self {
            left: value,
            right: value,
            top: value,
            bottom: value,
        }
    }

    /// Smallest inset, used to derive a single concentric radius when the
    /// detailed configuration uses different margins per side.
    pub fn min_inset(self) -> f64 {
        self.left.min(self.right).min(self.top).min(self.bottom)
    }

    fn non_negative(self) -> Self {
        Self {
            left: self.left.max(0.0),
            right: self.right.max(0.0),
            top: self.top.max(0.0),
            bottom: self.bottom.max(0.0),
        }
    }
}

impl From<&NumMargins> for DockInsets {
    fn from(m: &NumMargins) -> Self {
        Self {
            left: m.left as f64,
            right: m.right as f64,
            top: m.top as f64,
            bottom: m.bottom as f64,
        }
    }
}

/// Optional detailed margin block used for per-section overrides.
///
/// `knus` only implements `Decode` for optional scalar values, so a nested
/// optional node needs a small newtype that tracks whether the block was
/// present in the configuration.
#[derive(Debug, Default, Clone, PartialEq, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct OptionalMargins(pub Option<NumMargins>);

impl<S: knus::traits::ErrorSpan> knus::Decode<S> for OptionalMargins {
    fn decode_node(
        node: &knus::ast::SpannedNode<S>,
        ctx: &mut knus::decode::Context<S>,
    ) -> Result<Self, knus::errors::DecodeError<S>> {
        Ok(Self(Some(NumMargins::decode_node(node, ctx)?)))
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedLayerStyle {
    pub border_width: f64,
    pub border_radius: f64,
    pub border_color: Color,
    pub active_border_color: Color,
    pub padding: DockInsets,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedSeparatorStyle {
    pub width: f64,
    pub margin: f64,
    pub radius: f64,
    pub color: Color,
}

/// Final geometry and border values after applying the dock-wide defaults and
/// the per-section overrides.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedDockStyle {
    pub dock: ResolvedLayerStyle,
    pub dock_margins: DockInsets,
    pub workspaces: ResolvedLayerStyle,
    pub windows: ResolvedLayerStyle,
    pub workspace_gap: f64,
    pub window_gap: f64,
    pub workspace_separator: ResolvedSeparatorStyle,
    pub window_separator: ResolvedSeparatorStyle,
}

#[derive(Debug, Default, Copy, Eq, Clone, DecodeScalar, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum ShowTitles {
    #[default]
    Always,
    Focused,
    Never,
    Only,
}

/// What scrolling on the dock does.
#[derive(Debug, Default, Copy, Eq, Clone, DecodeScalar, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum ScrollAction {
    /// Cycle focus between the windows of the output (default behavior).
    #[default]
    Windows,
    /// Switch the active workspace of the dock output.
    Workspace,
    /// Resize the column of the window under the pointer.
    Resize,
}

fn icon_fallback_deserialize<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let opt_string = Option::<String>::deserialize(deserializer)?;
    match opt_string {
        Some(valor) => {
            let valor_trim = valor.trim();

            if valor_trim.ends_with(".png") || valor_trim.ends_with(".svg") {
                return Ok(Some(valor_trim.to_string()));
            }

            let tamanho = valor_trim.chars().count();
            if tamanho > 0 && tamanho <= 4 {
                return Ok(Some(valor_trim.to_string()));
            }
            Err(serde::de::Error::custom(format!(
                "Invalid icon-fallback: '{}'. Should be only one character, symbol, emoji or a path to an image file ending with .svg or .png.",
                valor_trim
            )))
        }
        None => Ok(None),
    }
}
#[derive(Debug, Clone, Decode, PartialEq, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub struct Windows {
    #[knus(child, default = dt_wi_hover_bg_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_wi_hover_bg_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub hover_bg_color: Color,

    #[knus(child, default = dt_family_owned(), unwrap(argument, decode_with = parse_family_owned))]
    #[serde(default = "dt_family_owned")]
    #[serde(deserialize_with = "deserialize_family_owned")]
    #[schemars(schema_with = "schema_family_owned")]
    pub font_family: FamilyOwned,

    #[knus(child, default = dt_wi_font_size(), unwrap(argument))]
    #[serde(default = "dt_wi_font_size")]
    pub font_size: i32,

    #[knus(child, default = dt_wi_line_height(), unwrap(argument))]
    #[serde(default = "dt_wi_line_height")]
    pub line_height: f64,

    #[knus(child, default = dt_wi_show_titles(), unwrap(argument))]
    #[serde(default = "dt_wi_show_titles")]
    pub show_titles: ShowTitles,

    #[knus(child, default = dt_wi_wrap_titles(), unwrap(argument))]
    #[serde(default = "dt_wi_wrap_titles")]
    pub wrap_titles: bool,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub icon_theme: Option<String>,

    #[knus(child, default = dt_wi_icon_size(), unwrap(argument))]
    #[serde(default = "dt_wi_icon_size")]
    pub icon_size: f64,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    #[serde(deserialize_with = "icon_fallback_deserialize")]
    pub icon_fallback: Option<String>,

    #[knus(child, default = dt_wi_icon_opacity(), unwrap(argument))]
    #[serde(default = "dt_wi_icon_opacity")]
    pub icon_opacity: f64,

    #[knus(child, default = dt_wi_active_icon_opacity(), unwrap(argument))]
    #[serde(default = "dt_wi_active_icon_opacity")]
    pub active_icon_opacity: f64,

    #[knus(child, default = dt_wi_title_width(), unwrap(argument))]
    #[serde(default = "dt_wi_title_width")]
    pub title_width: f64,

    #[knus(child, default = dt_wi_fg_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_wi_fg_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub fg_color: Color,

    #[knus(child, default = dt_wi_active_fg_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_wi_active_fg_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub active_fg_color: Color,

    #[knus(child, default = dt_wi_bg_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_wi_bg_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub bg_color: Color,

    #[knus(child, default = dt_wi_active_bg_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_wi_active_bg_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub active_bg_color: Color,

    #[knus(child, default, unwrap(argument, decode_with = parse_optional_color))]
    #[serde(default, deserialize_with = "option_color_translate")]
    #[schemars(schema_with = "schema_optional_color")]
    pub border_color: Option<Color>,

    #[knus(child, default, unwrap(argument, decode_with = parse_optional_color))]
    #[serde(default, deserialize_with = "option_color_translate")]
    #[schemars(schema_with = "schema_optional_color")]
    pub active_border_color: Option<Color>,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub border_width: Option<f64>,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub separator_width: Option<f64>,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub separator_margin: Option<f64>,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub separator_radius: Option<f64>,

    #[knus(child, default, unwrap(argument, decode_with = parse_optional_color))]
    #[serde(default, deserialize_with = "option_color_translate")]
    #[schemars(schema_with = "schema_optional_color")]
    pub separator_color: Option<Color>,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub border_radius: Option<f64>,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub padding: Option<f64>,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub gap: Option<f64>,

    #[knus(child, default)]
    #[serde(default)]
    pub margins: OptionalMargins,
}

impl Default for Windows {
    fn default() -> Self {
        Self {
            hover_bg_color: dt_wi_hover_bg_color(),
            font_family: dt_family_owned(),
            font_size: dt_wi_font_size(),
            line_height: dt_wi_line_height(),
            title_width: dt_wi_title_width(),
            show_titles: dt_wi_show_titles(),
            wrap_titles: dt_wi_wrap_titles(),
            icon_theme: None,
            icon_size: dt_wi_icon_size(),
            icon_fallback: None,
            icon_opacity: dt_wi_icon_opacity(),
            active_icon_opacity: dt_wi_active_icon_opacity(),
            fg_color: dt_wi_fg_color(),
            active_fg_color: dt_wi_active_fg_color(),
            bg_color: dt_wi_bg_color(),
            active_bg_color: dt_wi_active_bg_color(),
            border_color: None,
            active_border_color: None,
            border_width: None,
            border_radius: None,
            separator_color: None,
            separator_width: None,
            separator_margin: None,
            separator_radius: None,
            padding: None,
            gap: None,
            margins: OptionalMargins(None),
        }
    }
}

#[derive(Debug, Clone, Decode, PartialEq, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub struct Workspaces {
    #[knus(child, default = dt_rail_width(), unwrap(argument))]
    #[serde(default = "dt_rail_width")]
    pub rail_width: f64,

    #[knus(child, default = dt_family_owned(), unwrap(argument, decode_with = parse_family_owned))]
    #[serde(default = "dt_family_owned")]
    #[serde(deserialize_with = "deserialize_family_owned")]
    #[schemars(schema_with = "schema_family_owned")]
    pub font_family: FamilyOwned,

    #[knus(child, default = dt_wk_font_size(), unwrap(argument))]
    #[serde(default = "dt_wk_font_size")]
    pub font_size: i32,

    #[knus(child, default = dt_wk_show_titles(), unwrap(argument))]
    #[serde(default = "dt_wk_show_titles")]
    pub show_titles: bool,

    #[knus(child, default = dt_wk_fg_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_wk_fg_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub fg_color: Color,

    #[knus(child, default = dt_wk_active_fg_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_wk_active_fg_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub active_fg_color: Color,

    #[knus(child, default = dt_wk_bg_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_wk_bg_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub bg_color: Color,

    #[knus(child, default = dt_wk_active_bg_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_wk_active_bg_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub active_bg_color: Color,

    #[knus(child, default, unwrap(argument, decode_with = parse_optional_color))]
    #[serde(default, deserialize_with = "option_color_translate")]
    #[schemars(schema_with = "schema_optional_color")]
    pub border_color: Option<Color>,

    #[knus(child, default, unwrap(argument, decode_with = parse_optional_color))]
    #[serde(default, deserialize_with = "option_color_translate")]
    #[schemars(schema_with = "schema_optional_color")]
    pub active_border_color: Option<Color>,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub border_width: Option<f64>,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub border_radius: Option<f64>,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub separator_width: Option<f64>,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub separator_margin: Option<f64>,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub separator_radius: Option<f64>,

    #[knus(child, default, unwrap(argument, decode_with = parse_optional_color))]
    #[serde(default, deserialize_with = "option_color_translate")]
    #[schemars(schema_with = "schema_optional_color")]
    pub separator_color: Option<Color>,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub padding: Option<f64>,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub gap: Option<f64>,

    #[knus(child, default)]
    #[serde(default)]
    pub margins: OptionalMargins,
}

impl Default for Workspaces {
    fn default() -> Self {
        Self {
            rail_width: dt_rail_width(),
            font_family: dt_family_owned(),
            font_size: dt_wk_font_size(),
            show_titles: dt_wk_show_titles(),
            fg_color: dt_wk_fg_color(),
            active_fg_color: dt_wk_active_fg_color(),
            bg_color: dt_wk_bg_color(),
            active_bg_color: dt_wk_active_bg_color(),
            border_color: None,
            active_border_color: None,
            border_width: None,
            border_radius: None,
            separator_color: None,
            separator_width: None,
            separator_margin: None,
            separator_radius: None,
            padding: None,
            gap: None,
            margins: OptionalMargins(None),
        }
    }
}

#[derive(Debug, Clone, Decode, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(deny_unknown_fields)]
pub struct DockWidgetSection {
    #[knus(child, default = dt_widget_section_gap(), unwrap(argument))]
    #[serde(default = "dt_widget_section_gap")]
    pub gap: f64,

    #[knus(child, default = dt_widget_section_margins())]
    #[serde(default = "dt_widget_section_margins")]
    pub margins: NumMargins,

    #[knus(child, default = dt_widget_section_align(), unwrap(argument))]
    #[serde(default = "dt_widget_section_align")]
    pub align: Align,

    #[knus(child, default = dt_widget_section_separator_width(), unwrap(argument))]
    #[serde(default = "dt_widget_section_separator_width")]
    pub separator_width: f64,

    #[knus(child, default = dt_widget_section_separator_margin(), unwrap(argument))]
    #[serde(default = "dt_widget_section_separator_margin")]
    pub separator_margin: f64,

    #[knus(child, default = dt_widget_section_separator_radius(), unwrap(argument))]
    #[serde(default = "dt_widget_section_separator_radius")]
    pub separator_radius: f64,

    #[knus(child, default = dt_widget_section_separator_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_widget_section_separator_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub separator_color: Color,

    #[knus(children(name = "item"), default)]
    #[serde(default)]
    pub items: Vec<BoxedWidget>,
}

impl Default for DockWidgetSection {
    fn default() -> Self {
        Self {
            gap: dt_widget_section_gap(),
            margins: dt_widget_section_margins(),
            align: dt_widget_section_align(),
            separator_width: dt_widget_section_separator_width(),
            separator_margin: dt_widget_section_separator_margin(),
            separator_radius: dt_widget_section_separator_radius(),
            separator_color: dt_widget_section_separator_color(),
            items: Vec::new(),
        }
    }
}

#[derive(Debug, Decode, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(deny_unknown_fields)]
pub struct DockConfig {
    #[knus(child, default = dt_pop_on_focus_change(), unwrap(argument))]
    #[serde(default = "dt_pop_on_focus_change")]
    pub pop_on_focus_change: bool,

    #[knus(child, default = dt_pop_duration(), unwrap(argument))]
    #[serde(default = "dt_pop_duration")]
    pub pop_duration: u64,

    #[knus(child, default = dt_focus_transition_duration(), unwrap(argument))]
    #[serde(default = "dt_focus_transition_duration")]
    pub focus_transition_duration: u64,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub focus_animation_curve: Curve,

    #[knus(child, default = dt_hover_transition_duration(), unwrap(argument))]
    #[serde(default = "dt_hover_transition_duration")]
    pub hover_transition_duration: u64,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub hover_animation_curve: Curve,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub grid_align: Align,

    #[knus(child, default = dt_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub color: Color,

    #[knus(child, default = dt_border_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_border_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub border_color: Color,

    #[knus(child, default = dt_active_border_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_active_border_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub active_border_color: Color,

    #[knus(child, default = dt_border_width(), unwrap(argument))]
    #[serde(default = "dt_border_width")]
    pub border_width: f64,

    #[knus(child, default = dt_border_radius(), unwrap(argument))]
    #[serde(default = "dt_border_radius")]
    pub border_radius: f64,

    /// Uniform inner padding inherited by workspaces and windows.
    #[knus(child, default = dt_padding(), unwrap(argument))]
    #[serde(default = "dt_padding")]
    pub padding: f64,

    /// Gap between windows. `windows.gap` overrides it when set.
    #[knus(child, default = dt_gap(), unwrap(argument))]
    #[serde(default = "dt_gap")]
    pub gap: f64,

    /// Gap between workspace groups. `workspaces.gap` overrides it when set.
    #[knus(child, default = dt_section_gap(), unwrap(argument))]
    #[serde(default = "dt_section_gap")]
    pub section_gap: f64,

    #[knus(child, default = dt_separator_width(), unwrap(argument))]
    #[serde(default = "dt_separator_width")]
    pub separator_width: f64,

    /// Optional separator margin. Defaults to the resolved padding.
    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub separator_margin: Option<f64>,

    /// Optional separator radius. Defaults to `separator-width / 2`.
    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub separator_radius: Option<f64>,

    #[knus(child, default = dt_separator_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_separator_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub separator_color: Color,

    #[knus(child, default = dt_margin())]
    #[serde(default = "dt_margin")]
    pub margins: NumMargins,

    #[knus(child, default = dt_workspaces())]
    #[serde(default = "dt_workspaces")]
    pub workspaces: Workspaces,

    #[knus(child, default = dt_windows())]
    #[serde(default = "dt_windows")]
    pub windows: Windows,

    #[knus(child, default = dt_scroll_action(), unwrap(argument))]
    #[serde(default = "dt_scroll_action")]
    pub scroll_action: ScrollAction,

    #[knus(child, default = dt_scroll_resize_step(), unwrap(argument))]
    #[serde(default = "dt_scroll_resize_step")]
    pub scroll_resize_step: f64,

    #[knus(child, default = dt_scroll_cooldown_ms(), unwrap(argument))]
    #[serde(default = "dt_scroll_cooldown_ms")]
    pub scroll_cooldown_ms: u64,

    #[knus(child, default)]
    #[serde(default)]
    pub widgets_start: DockWidgetSection,

    #[knus(child, default)]
    #[serde(default)]
    pub widgets_end: DockWidgetSection,
}

impl DockConfig {
    /// Proportion of the working area added or removed per resize scroll event.
    /// Clamped so a malformed configuration cannot resize a column off-screen.
    pub fn scroll_resize_step_clamped(&self) -> f64 {
        if self.scroll_resize_step.is_finite() {
            self.scroll_resize_step.clamp(0.01, 0.25)
        } else {
            dt_scroll_resize_step()
        }
    }
}

impl DockConfig {
    /// Resolve the global dock style plus the per-section overrides.
    ///
    /// A zero outer radius is a global "flat" switch: every rounded element,
    /// including separators, is drawn with square corners.
    pub fn resolved_style(&self) -> ResolvedDockStyle {
        let dock_border = self.border_width.max(0.0);
        let dock_radius = self.border_radius.max(0.0);
        let flat = dock_radius <= f64::EPSILON;
        let dock_margins = DockInsets::from(&self.margins).non_negative();
        let default_padding = DockInsets::uniform(self.padding.max(0.0));

        let workspace_border = self.workspaces.border_width.unwrap_or(dock_border).max(0.0);
        let window_border = self.windows.border_width.unwrap_or(dock_border).max(0.0);

        let workspace_padding = self
            .workspaces
            .margins
            .0
            .as_ref()
            .map(DockInsets::from)
            .or_else(|| self.workspaces.padding.map(DockInsets::uniform))
            .unwrap_or(default_padding)
            .non_negative();
        let window_padding = self
            .windows
            .margins
            .0
            .as_ref()
            .map(DockInsets::from)
            .or_else(|| self.windows.padding.map(DockInsets::uniform))
            .unwrap_or(default_padding)
            .non_negative();

        let workspace_radius = if flat {
            0.0
        } else {
            self.workspaces
                .border_radius
                .map(|radius| radius.max(0.0))
                .unwrap_or_else(|| (dock_radius - dock_border - dock_margins.min_inset()).max(0.0))
        };
        let window_radius = if flat {
            0.0
        } else {
            self.windows
                .border_radius
                .map(|radius| radius.max(0.0))
                .unwrap_or_else(|| {
                    (workspace_radius - workspace_border - workspace_padding.min_inset()).max(0.0)
                })
        };

        let workspace_gap = self.workspaces.gap.unwrap_or(self.section_gap).max(0.0);
        let window_gap = self.windows.gap.unwrap_or(self.gap).max(0.0);

        let workspace_separator_width = self
            .workspaces
            .separator_width
            .unwrap_or(self.separator_width)
            .max(0.0);
        let window_separator_width = self
            .windows
            .separator_width
            .unwrap_or(self.separator_width)
            .max(0.0);
        let workspace_separator_margin = self
            .workspaces
            .separator_margin
            .or(self.separator_margin)
            .unwrap_or_else(|| workspace_padding.min_inset())
            .max(0.0);
        let window_separator_margin = self
            .windows
            .separator_margin
            .or(self.separator_margin)
            .unwrap_or_else(|| window_padding.min_inset())
            .max(0.0);
        let workspace_separator_radius = if flat {
            0.0
        } else {
            self.workspaces
                .separator_radius
                .or(self.separator_radius)
                .map(|radius| radius.max(0.0).min(workspace_separator_width / 2.0))
                .unwrap_or(workspace_separator_width / 2.0)
        };
        let window_separator_radius = if flat {
            0.0
        } else {
            self.windows
                .separator_radius
                .or(self.separator_radius)
                .map(|radius| radius.max(0.0).min(window_separator_width / 2.0))
                .unwrap_or(window_separator_width / 2.0)
        };

        ResolvedDockStyle {
            dock: ResolvedLayerStyle {
                border_width: dock_border,
                border_radius: dock_radius,
                border_color: self.border_color,
                active_border_color: self.active_border_color,
                padding: DockInsets::ZERO,
            },
            dock_margins,
            workspaces: ResolvedLayerStyle {
                border_width: workspace_border,
                border_radius: workspace_radius,
                border_color: self.workspaces.border_color.unwrap_or(self.border_color),
                active_border_color: self
                    .workspaces
                    .active_border_color
                    .unwrap_or(self.active_border_color),
                padding: workspace_padding,
            },
            windows: ResolvedLayerStyle {
                border_width: window_border,
                border_radius: window_radius,
                border_color: self.windows.border_color.unwrap_or(self.border_color),
                active_border_color: self
                    .windows
                    .active_border_color
                    .unwrap_or(self.active_border_color),
                padding: window_padding,
            },
            workspace_gap,
            window_gap,
            workspace_separator: ResolvedSeparatorStyle {
                width: workspace_separator_width,
                margin: workspace_separator_margin,
                radius: workspace_separator_radius,
                color: self
                    .workspaces
                    .separator_color
                    .unwrap_or(self.separator_color),
            },
            window_separator: ResolvedSeparatorStyle {
                width: window_separator_width,
                margin: window_separator_margin,
                radius: window_separator_radius,
                color: self.windows.separator_color.unwrap_or(self.separator_color),
            },
        }
    }
}

impl Default for DockConfig {
    fn default() -> Self {
        Self {
            pop_on_focus_change: dt_pop_on_focus_change(),
            pop_duration: dt_pop_duration(),
            focus_transition_duration: dt_focus_transition_duration(),
            focus_animation_curve: Curve::default(),
            hover_transition_duration: dt_hover_transition_duration(),
            hover_animation_curve: Curve::default(),
            grid_align: Align::default(),
            color: dt_color(),
            border_color: dt_border_color(),
            active_border_color: dt_active_border_color(),
            border_width: dt_border_width(),
            border_radius: dt_border_radius(),
            padding: dt_padding(),
            gap: dt_gap(),
            section_gap: dt_section_gap(),
            separator_width: dt_separator_width(),
            separator_margin: None,
            separator_radius: None,
            separator_color: dt_separator_color(),
            margins: dt_margin(),
            workspaces: Workspaces::default(),
            windows: Windows::default(),
            scroll_action: dt_scroll_action(),
            scroll_resize_step: dt_scroll_resize_step(),
            scroll_cooldown_ms: dt_scroll_cooldown_ms(),
            widgets_start: DockWidgetSection::default(),
            widgets_end: DockWidgetSection::default(),
        }
    }
}

// Default values shared by the KDL and JSON decoders.
macro_rules! def_fallback {
    ($func_name:ident, $ret_type:ty, $value:expr) => {
        pub fn $func_name() -> $ret_type {
            $value
        }
    };
}
def_fallback!(dt_pop_on_focus_change, bool, true);
def_fallback!(dt_pop_duration, u64, 1500);
def_fallback!(dt_focus_transition_duration, u64, 260);
def_fallback!(dt_hover_transition_duration, u64, 160);
def_fallback!(dt_rail_width, f64, 3.0);
def_fallback!(dt_color, Color, Color::rgba(0, 0, 0, 255));
def_fallback!(dt_border_color, Color, Color::rgba(0, 0, 0, 0));
def_fallback!(
    dt_active_border_color,
    Color,
    Color::rgba(255, 255, 255, 30)
);
def_fallback!(dt_border_width, f64, 0.0);
def_fallback!(dt_border_radius, f64, 10.0);
def_fallback!(dt_padding, f64, 5.0);
def_fallback!(dt_gap, f64, 0.0);
def_fallback!(dt_section_gap, f64, 20.0);
def_fallback!(dt_separator_width, f64, 0.0);
def_fallback!(dt_separator_color, Color, Color::rgba(255, 255, 255, 50));
def_fallback!(
    dt_margin,
    NumMargins,
    NumMargins {
        left: 3,
        right: 3,
        top: 3,
        bottom: 3
    }
);

def_fallback!(dt_workspaces, Workspaces, Workspaces::default());
def_fallback!(dt_wk_font_size, i32, 26);
def_fallback!(dt_wk_show_titles, bool, false);
def_fallback!(dt_wk_fg_color, Color, Color::rgba(200, 207, 220, 255));
def_fallback!(
    dt_wk_active_fg_color,
    Color,
    Color::rgba(165, 202, 255, 255)
);
def_fallback!(dt_wk_bg_color, Color, Color::rgba(0, 0, 0, 0));
def_fallback!(dt_wk_active_bg_color, Color, Color::rgba(0, 0, 0, 0));

// window_button WindowButton
def_fallback!(dt_windows, Windows, Windows::default());
def_fallback!(dt_wi_font_size, i32, 16);
def_fallback!(dt_wi_line_height, f64, 1.4);
def_fallback!(dt_wi_title_width, f64, 60.0);
def_fallback!(dt_wi_show_titles, ShowTitles, ShowTitles::Focused);
def_fallback!(dt_wi_wrap_titles, bool, false);
def_fallback!(dt_wi_icon_size, f64, 32.0);
def_fallback!(dt_wi_icon_opacity, f64, 0.5);
def_fallback!(dt_wi_active_icon_opacity, f64, 1.0);
def_fallback!(dt_wi_fg_color, Color, Color::rgba(255, 255, 255, 80));
def_fallback!(
    dt_wi_active_fg_color,
    Color,
    Color::rgba(255, 255, 255, 160)
);
def_fallback!(dt_wi_bg_color, Color, Color::rgba(0, 0, 0, 0));
def_fallback!(dt_wi_active_bg_color, Color, Color::rgba(255, 255, 255, 17));
def_fallback!(dt_wi_hover_bg_color, Color, Color::rgba(255, 255, 255, 18));
def_fallback!(dt_scroll_action, ScrollAction, ScrollAction::Windows);
def_fallback!(dt_scroll_resize_step, f64, 0.05);
def_fallback!(dt_scroll_cooldown_ms, u64, 120);

def_fallback!(dt_widget_section_gap, f64, 8.0);
def_fallback!(
    dt_widget_section_margins,
    NumMargins,
    NumMargins {
        left: 4,
        right: 4,
        top: 4,
        bottom: 4
    }
);
def_fallback!(dt_widget_section_align, Align, Align::CenterCenter);
def_fallback!(dt_widget_section_separator_width, f64, 0.0);
def_fallback!(dt_widget_section_separator_margin, f64, 6.0);
def_fallback!(dt_widget_section_separator_radius, f64, 0.0);
def_fallback!(
    dt_widget_section_separator_color,
    Color,
    Color::rgba(255, 255, 255, 50)
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_decode_dock_configs() {
        let kdl = r##"
dock {
    edge "bottom"
    grid-align "center-center"
    color "#111111"
    border-color "#111111"
    border-width 2
    border-radius 15
    margins {
        left 4
        right 4
        top 4
        bottom 4
    }
    workspaces{
        font-family "mono"
        font-size 12
        show-titles true
        fg-color "#ffffff"
        active-fg-color "#0000ff"
        bg-color "#000000"
        active-bg-color "#00ff00"
        border-color "#333333"
        active-border-color "#222222"
        border-width 2
        border-radius 15
        separator-width 2.0
        separator-margin 5.0
        separator-radius 2.0
        separator-color "#333333"
        gap 8
        margins {
            left 4
            right 4
            top 4
            bottom 4
        }
    }
    windows {
        font-family "mono"
        font-size 12
        line-height 1.3
        title-width 48
        show-titles "always"
        wrap-titles true
        icon-theme "Adwaita"
        icon-size 24
        icon-fallback "?"
        icon-opacity 0.5
        active-icon-opacity 1
        fg-color "#ffffff"
        active-fg-color "#0000ff"
        bg-color "#000000"
        active-bg-color "#00ff00"
        border-color "#000000"
        active-border-color "#000000"
        border-width 2
        border-radius 15
        separator-width 2.0
        separator-margin 5.0
        separator-radius 2.0
        separator-color "#333333"
        gap 4
        margins {
            left 2
            right 2
            top 2
            bottom 2
        }
    }
}
"##;
        let parsed: Vec<crate::def::WidgetConf> = knus::parse("test", kdl).unwrap();
        if let crate::def::WidgetConf::Dock(dock) = &parsed[0] {
            let dock_config = &dock.widget;
            assert!(matches!(dock_config.grid_align, Align::CenterCenter));
            assert_eq!(dock_config.color, parse_color("#111111").unwrap());
            assert_eq!(dock_config.border_color, parse_color("#111111").unwrap());
            assert_eq!(dock_config.border_width, 2.0);
            assert_eq!(dock_config.border_radius, 15.0);
            assert_eq!(
                dock_config.margins,
                NumMargins {
                    left: 4,
                    right: 4,
                    top: 4,
                    bottom: 4,
                }
            );

            //workspaces
            assert_eq!(dock_config.workspaces.font_size, 12);
            assert_eq!(dock_config.workspaces.show_titles, true);
            assert_eq!(
                dock_config.workspaces.fg_color,
                parse_color("#ffffff").unwrap()
            );
            assert_eq!(
                dock_config.workspaces.active_fg_color,
                parse_color("#0000ff").unwrap()
            );
            assert_eq!(
                dock_config.workspaces.bg_color,
                parse_color("#000000").unwrap()
            );
            assert_eq!(
                dock_config.workspaces.active_bg_color,
                parse_color("#00ff00").unwrap()
            );
            assert_eq!(
                dock_config.workspaces.border_color,
                Some(parse_color("#333333").unwrap())
            );
            assert_eq!(
                dock_config.workspaces.active_border_color,
                Some(parse_color("#222222").unwrap())
            );
            assert_eq!(dock_config.workspaces.border_width, Some(2.0));
            assert_eq!(dock_config.workspaces.border_radius, Some(15.0));
            assert_eq!(dock_config.workspaces.separator_width, Some(2.0));
            assert_eq!(dock_config.workspaces.separator_margin, Some(5.0));
            assert_eq!(dock_config.workspaces.separator_radius, Some(2.0));
            assert_eq!(
                dock_config.workspaces.separator_color,
                Some(parse_color("#333333").unwrap())
            );
            assert_eq!(dock_config.workspaces.gap, Some(8.0));
            assert_eq!(
                dock_config.workspaces.margins,
                OptionalMargins(Some(NumMargins {
                    left: 4,
                    right: 4,
                    top: 4,
                    bottom: 4,
                }))
            );

            //window_button
            assert_eq!(dock_config.windows.font_size, 12);
            assert_eq!(dock_config.windows.title_width, 48.0);
            assert!(matches!(
                dock_config.windows.show_titles,
                ShowTitles::Always
            ));
            assert_eq!(dock_config.windows.wrap_titles, true);
            assert_eq!(dock_config.windows.icon_theme.as_ref().unwrap(), "Adwaita");
            assert_eq!(dock_config.windows.icon_size, 24.0);
            assert_eq!(dock_config.windows.line_height, 1.3);
            assert_eq!(dock_config.windows.icon_opacity, 0.5);
            assert_eq!(dock_config.windows.active_icon_opacity, 1.0);
            assert_eq!(dock_config.windows.icon_fallback.as_ref().unwrap(), "?");
            assert_eq!(
                dock_config.windows.fg_color,
                parse_color("#ffffff").unwrap()
            );
            assert_eq!(
                dock_config.windows.active_fg_color,
                parse_color("#0000ff").unwrap()
            );
            assert_eq!(
                dock_config.windows.bg_color,
                parse_color("#000000").unwrap()
            );
            assert_eq!(
                dock_config.windows.active_bg_color,
                parse_color("#00ff00").unwrap()
            );
            assert_eq!(
                dock_config.windows.border_color,
                Some(parse_color("#000000").unwrap())
            );
            assert_eq!(
                dock_config.windows.active_border_color,
                Some(parse_color("#000000").unwrap())
            );
            assert_eq!(dock_config.windows.border_width, Some(2.0));
            assert_eq!(dock_config.windows.border_radius, Some(15.0));
            assert_eq!(dock_config.windows.separator_width, Some(2.0));
            assert_eq!(dock_config.windows.separator_margin, Some(5.0));
            assert_eq!(dock_config.windows.separator_radius, Some(2.0));
            assert_eq!(
                dock_config.windows.separator_color,
                Some(parse_color("#333333").unwrap())
            );
            assert_eq!(dock_config.windows.gap, Some(4.0));
            assert_eq!(
                dock_config.windows.margins,
                OptionalMargins(Some(NumMargins {
                    left: 2,
                    right: 2,
                    top: 2,
                    bottom: 2,
                }))
            );
        } else {
            panic!("Expected Dock widget");
        }
    }
}

#[cfg(test)]
mod integration_tests {
    use super::*;
    use crate::def::{parse_jsonc, parse_kdl, WidgetConf};

    #[test]
    fn focus_pop_defaults_to_enabled_and_can_be_disabled_in_kdl_and_json() {
        assert!(DockConfig::default().pop_on_focus_change);
        for (value, expected) in [(None, true), (Some(true), true), (Some(false), false)] {
            let kdl_option = value
                .map(|v| format!("pop-on-focus-change {v};"))
                .unwrap_or_default();
            let json_option = value
                .map(|v| format!(r#", "pop-on-focus-change":{v}"#))
                .unwrap_or_default();
            let kdl = parse_kdl(&format!(r#"dock {{ edge "left"; {kdl_option} }}"#)).unwrap();
            let json = parse_jsonc(&format!(
                r#"{{"widgets":[{{"type":"dock","edge":"left"{json_option}}}]}}"#
            ))
            .unwrap();
            for root in [kdl, json] {
                let WidgetConf::Dock(dock) = &root.widgets[0] else {
                    panic!("Expected dock")
                };
                assert_eq!(dock.widget.pop_on_focus_change, expected);
            }
        }
    }

    #[test]
    fn standalone_example_configures_the_dock() {
        let root = parse_kdl(include_str!("../../../../../doc/config/dock.kdl")).unwrap();
        let WidgetConf::Dock(dock) = &root.widgets[0] else {
            panic!("Expected dock")
        };
        assert!(dock.common.pinnable);
        assert!(!dock.common.pin_on_startup);
        assert_eq!(dock.widget.hover_transition_duration, 160);
        assert_eq!(dock.widget.hover_animation_curve, Curve::EaseCubic);
        assert!(dock.widget.workspaces.show_titles);
        assert_eq!(dock.widget.windows.title_width, 260.0);
        assert_eq!(dock.widget.windows.icon_fallback.as_deref(), Some("?"));
        assert_eq!(dock.widget.scroll_action, ScrollAction::Windows);
        assert_eq!(dock.widget.scroll_resize_step, 0.05);
        assert_eq!(dock.widget.scroll_cooldown_ms, 120);
    }

    #[test]
    fn json_dock_uses_kebab_case_for_nested_options() {
        let root = parse_jsonc(
            r##"{"widgets":[{
            "type":"dock", "edge":"left", "border-radius":17,
            "workspaces":{"show-titles":true,"font-size":19},
            "windows":{"show-titles":"only","icon-size":24,"title-width":150,
                "active-bg-color":"#123456","icon-fallback":"?"}
        }]}"##,
        )
        .unwrap();
        let WidgetConf::Dock(dock) = &root.widgets[0] else {
            panic!("Expected dock")
        };
        assert_eq!(dock.widget.border_radius, 17.0);
        assert_eq!(dock.widget.workspaces.font_size, 19);
        assert!(dock.widget.workspaces.show_titles);
        assert_eq!(dock.widget.windows.show_titles, ShowTitles::Only);
        assert_eq!(dock.widget.windows.title_width, 150.0);
        assert_eq!(dock.widget.windows.icon_size, 24.0);
        assert_eq!(
            dock.widget.windows.active_bg_color,
            parse_color("#123456").unwrap()
        );
    }

    #[test]
    fn motion_settings_decode_from_kdl_and_json() {
        let kdl = parse_kdl(
            r##"dock {
            edge "bottom"
            pop-duration 1900
            focus-transition-duration 420
            focus-animation-curve "ease-quad"
            hover-transition-duration 0
            hover-animation-curve "ease-quad"
            workspaces { rail-width 4; }
            windows { hover-bg-color "#12345678"; }
        }"##,
        )
        .unwrap();
        let json = parse_jsonc(
            r##"{"widgets":[{"type":"dock","edge":"bottom",
            "pop-duration":1900,"focus-transition-duration":420,"focus-animation-curve":"EaseQuad",
            "hover-transition-duration":0,"hover-animation-curve":"EaseQuad",
            "workspaces":{"rail-width":4},"windows":{"hover-bg-color":"#12345678"}}]}"##,
        )
        .unwrap();
        for root in [kdl, json] {
            let WidgetConf::Dock(dock) = &root.widgets[0] else {
                panic!("Expected dock")
            };
            assert_eq!(dock.widget.pop_duration, 1900);
            assert_eq!(dock.widget.focus_transition_duration, 420);
            assert_eq!(dock.widget.focus_animation_curve, Curve::EaseQuad);
            assert_eq!(dock.widget.hover_transition_duration, 0);
            assert_eq!(dock.widget.hover_animation_curve, Curve::EaseQuad);
            assert_eq!(dock.widget.workspaces.rail_width, 4.0);
            assert_eq!(
                dock.widget.windows.hover_bg_color,
                parse_color("#12345678").unwrap()
            );
        }
    }

    #[test]
    fn scroll_settings_decode_from_kdl_and_json() {
        let kdl = parse_kdl(
            r##"dock {
            edge "bottom"
            scroll-action "resize"
            scroll-resize-step 0.08
            scroll-cooldown-ms 250
        }"##,
        )
        .unwrap();
        let json = parse_jsonc(
            r##"{"widgets":[{"type":"dock","edge":"bottom",
            "scroll-action":"workspace","scroll-resize-step":0.5,"scroll-cooldown-ms":0}]}"##,
        )
        .unwrap();
        let WidgetConf::Dock(dock) = &kdl.widgets[0] else {
            panic!("Expected dock")
        };
        assert_eq!(dock.widget.scroll_action, ScrollAction::Resize);
        assert_eq!(dock.widget.scroll_resize_step, 0.08);
        assert_eq!(dock.widget.scroll_cooldown_ms, 250);
        assert_eq!(dock.widget.scroll_resize_step_clamped(), 0.08);

        let WidgetConf::Dock(dock) = &json.widgets[0] else {
            panic!("Expected dock")
        };
        assert_eq!(dock.widget.scroll_action, ScrollAction::Workspace);
        assert_eq!(dock.widget.scroll_cooldown_ms, 0);
        assert_eq!(dock.widget.scroll_resize_step_clamped(), 0.25);
    }

    #[test]
    fn scroll_defaults_to_windows_without_changing_behavior() {
        let config = DockConfig::default();
        assert_eq!(config.scroll_action, ScrollAction::Windows);
        assert_eq!(config.scroll_resize_step, 0.05);
        assert_eq!(config.scroll_cooldown_ms, 120);
    }

    #[test]
    fn scroll_resize_step_clamps_bounds_and_rejects_non_finite() {
        for (raw, expected) in [
            (0.0, 0.01),
            (-1.0, 0.01),
            (0.01, 0.01),
            (0.25, 0.25),
            (0.5, 0.25),
            (f64::NAN, 0.05),
            (f64::INFINITY, 0.05),
            (f64::NEG_INFINITY, 0.05),
        ] {
            let config = DockConfig {
                scroll_resize_step: raw,
                ..Default::default()
            };
            assert_eq!(config.scroll_resize_step_clamped(), expected);
        }
    }

    #[test]
    fn resolved_style_inherits_defaults_and_derives_concentric_radii() {
        let style = DockConfig::default().resolved_style();
        assert_eq!(style.dock.border_width, 0.0);
        assert_eq!(style.dock.border_radius, 10.0);
        assert_eq!(style.dock.border_color, dt_border_color());
        assert_eq!(style.dock.active_border_color, dt_active_border_color());
        assert_eq!(style.dock.padding, DockInsets::ZERO);
        assert_eq!(style.dock_margins, DockInsets::uniform(3.0));

        assert_eq!(style.workspaces.border_width, 0.0);
        assert_eq!(style.workspaces.border_radius, 7.0);
        assert_eq!(style.workspaces.border_color, dt_border_color());
        assert_eq!(
            style.workspaces.active_border_color,
            dt_active_border_color()
        );
        assert_eq!(style.workspaces.padding, DockInsets::uniform(5.0));

        assert_eq!(style.windows.border_width, 0.0);
        assert_eq!(style.windows.border_radius, 2.0);
        assert_eq!(style.windows.border_color, dt_border_color());
        assert_eq!(style.windows.active_border_color, dt_active_border_color());
        assert_eq!(style.windows.padding, DockInsets::uniform(5.0));

        assert_eq!(style.workspace_gap, 20.0);
        assert_eq!(style.window_gap, 0.0);

        for separator in [style.workspace_separator, style.window_separator] {
            assert_eq!(separator.width, 0.0);
            assert_eq!(separator.margin, 5.0);
            assert_eq!(separator.radius, 0.0);
            assert_eq!(separator.color, dt_separator_color());
        }
    }

    #[test]
    fn resolved_style_applies_section_overrides_precedence_and_clamping() {
        let mut config = DockConfig {
            border_width: 2.0,
            border_radius: 20.0,
            border_color: parse_color("#112233").unwrap(),
            active_border_color: parse_color("#445566").unwrap(),
            padding: 6.0,
            gap: 8.0,
            section_gap: 24.0,
            separator_width: 4.0,
            separator_color: parse_color("#778899").unwrap(),
            margins: NumMargins {
                left: 4,
                right: 2,
                top: 5,
                bottom: 3,
            },
            ..Default::default()
        };

        config.workspaces.padding = Some(3.0);
        config.workspaces.margins = OptionalMargins(Some(NumMargins {
            left: 4,
            right: 1,
            top: 2,
            bottom: 5,
        }));
        config.workspaces.gap = Some(30.0);
        config.workspaces.separator_radius = Some(10.0);

        config.windows.border_width = Some(1.0);
        config.windows.border_color = Some(parse_color("#abcdef").unwrap());
        config.windows.active_border_color = Some(parse_color("#fedcba").unwrap());
        config.windows.padding = Some(7.0);
        config.windows.gap = Some(12.0);
        config.windows.separator_width = Some(6.0);
        config.windows.separator_margin = Some(9.0);
        config.windows.separator_radius = Some(1.5);
        config.windows.separator_color = Some(parse_color("#010203").unwrap());

        let style = config.resolved_style();
        assert_eq!(style.workspaces.border_width, 2.0);
        assert_eq!(style.workspaces.border_radius, 16.0);
        assert_eq!(
            style.workspaces.padding,
            DockInsets::from(&config.workspaces.margins.0.unwrap())
        );
        assert_eq!(style.workspaces.border_color, config.border_color);
        assert_eq!(
            style.workspaces.active_border_color,
            config.active_border_color
        );
        assert_eq!(style.workspace_gap, 30.0);
        assert_eq!(style.workspace_separator.width, 4.0);
        assert_eq!(style.workspace_separator.margin, 1.0);
        assert_eq!(style.workspace_separator.radius, 2.0);
        assert_eq!(style.workspace_separator.color, config.separator_color);

        assert_eq!(style.windows.border_width, 1.0);
        assert_eq!(style.windows.border_radius, 13.0);
        assert_eq!(style.windows.padding, DockInsets::uniform(7.0));
        assert_eq!(style.windows.border_color, parse_color("#abcdef").unwrap());
        assert_eq!(
            style.windows.active_border_color,
            parse_color("#fedcba").unwrap()
        );
        assert_eq!(style.window_gap, 12.0);
        assert_eq!(style.window_separator.width, 6.0);
        assert_eq!(style.window_separator.margin, 9.0);
        assert_eq!(style.window_separator.radius, 1.5);
        assert_eq!(
            style.window_separator.color,
            parse_color("#010203").unwrap()
        );
    }

    #[test]
    fn resolved_style_zero_outer_radius_forces_flat_corners_and_clamps_negatives() {
        let mut config = DockConfig {
            border_radius: 0.0,
            border_width: -3.0,
            padding: -2.0,
            gap: -4.0,
            section_gap: -5.0,
            separator_width: 4.0,
            separator_radius: Some(2.0),
            margins: NumMargins {
                left: -2,
                right: 4,
                top: 0,
                bottom: -1,
            },
            ..Default::default()
        };
        config.workspaces.border_radius = Some(12.0);
        config.workspaces.padding = Some(-3.0);
        config.windows.border_radius = Some(8.0);
        config.windows.separator_radius = Some(2.0);
        config.windows.margins = OptionalMargins(Some(NumMargins {
            left: -4,
            right: 2,
            top: -1,
            bottom: 3,
        }));

        let style = config.resolved_style();
        assert_eq!(style.dock.border_width, 0.0);
        assert_eq!(style.dock.border_radius, 0.0);
        assert_eq!(
            style.dock_margins,
            DockInsets {
                left: 0.0,
                right: 4.0,
                top: 0.0,
                bottom: 0.0,
            }
        );
        assert_eq!(style.workspaces.border_radius, 0.0);
        assert_eq!(style.workspaces.padding, DockInsets::ZERO);
        assert_eq!(style.windows.border_radius, 0.0);
        assert_eq!(
            style.windows.padding,
            DockInsets {
                left: 0.0,
                right: 2.0,
                top: 0.0,
                bottom: 3.0,
            }
        );
        assert_eq!(style.workspace_gap, 0.0);
        assert_eq!(style.window_gap, 0.0);
        assert_eq!(style.workspace_separator.radius, 0.0);
        assert_eq!(style.window_separator.radius, 0.0);
    }

    #[test]
    fn unified_style_and_optional_overrides_match_between_kdl_and_json() {
        let kdl = parse_kdl(
            r##"dock {
            edge "bottom"
            border-color "#111111"
            active-border-color "#222222"
            border-width 1
            border-radius 16
            padding 6
            gap 10
            section-gap 24
            separator-width 4
            separator-color "#333333"
            workspaces {
                border-color ""
                padding 4
            }
            windows {
                active-border-color ""
                separator-margin 8
                margins { left 2; right 4; top 6; bottom 8; }
            }
        }"##,
        )
        .unwrap();
        let json = parse_jsonc(
            r##"{"widgets":[{
            "type":"dock",
            "edge":"bottom",
            "border-color":"#111111",
            "active-border-color":"#222222",
            "border-width":1,
            "border-radius":16,
            "padding":6,
            "gap":10,
            "section-gap":24,
            "separator-width":4,
            "separator-color":"#333333",
            "workspaces":{"border-color":null,"padding":4},
            "windows":{"active-border-color":null,"separator-margin":8,"margins":{"left":2,"right":4,"top":6,"bottom":8}}
        }]}"##,
        )
        .unwrap();
        let (WidgetConf::Dock(kdl_dock), WidgetConf::Dock(json_dock)) =
            (&kdl.widgets[0], &json.widgets[0])
        else {
            panic!("Expected dock widgets");
        };
        assert_eq!(kdl_dock.widget.workspaces.border_color, None);
        assert_eq!(json_dock.widget.workspaces.border_color, None);
        assert_eq!(kdl_dock.widget.windows.active_border_color, None);
        assert_eq!(json_dock.widget.windows.active_border_color, None);
        let style = kdl_dock.widget.resolved_style();
        assert_eq!(style, json_dock.widget.resolved_style());
        assert_eq!(
            style.workspaces.border_color,
            parse_color("#111111").unwrap()
        );
        assert_eq!(
            style.windows.active_border_color,
            parse_color("#222222").unwrap()
        );
        assert_eq!(style.workspaces.padding, DockInsets::uniform(4.0));
        assert_eq!(style.workspaces.border_radius, 12.0);
        assert_eq!(style.windows.border_radius, 7.0);
        assert_eq!(style.workspace_separator.radius, 2.0);
        assert_eq!(style.window_separator.margin, 8.0);
    }

    #[test]
    fn all_dock_examples_parse_cleanly() {
        for source in [
            include_str!("../../../../../doc/config/dock.kdl"),
            include_str!("../../../../../doc/config/dock-left.kdl"),
            include_str!("../../../../../doc/config/dock-right.kdl"),
        ] {
            let root = parse_kdl(source).unwrap();
            assert!(matches!(root.widgets.as_slice(), [WidgetConf::Dock(_)]));
        }
    }

    #[test]
    fn widgets_start_and_end_decode_from_kdl_and_json() {
        let kdl = parse_kdl(
            r##"dock {
            edge "bottom"
            widgets-start {
                gap 12
                align "bottom-center"
                separator-width 2
                separator-margin 8
                separator-radius 1
                separator-color "#11223344"
                margins {
                    left 6
                    right 7
                    top 2
                    bottom 3
                }
                item "text" {
                    preset "time" {
                        format "%H:%M"
                    }
                }
            }
            widgets-end {
                gap 6
                item "ring" {
                    preset "cpu" {}
                }
                item "tray" {
                    icon-size 22
                }
            }
        }"##,
        )
        .unwrap();

        let json = parse_jsonc(
            r##"{"widgets":[{
                "type": "dock",
                "edge": "bottom",
                "widgets-start": {
                    "gap": 12,
                    "align": "bottom-center",
                    "separator-width": 2,
                    "separator-margin": 8,
                    "separator-radius": 1,
                    "separator-color": "#11223344",
                    "margins": { "left": 6, "right": 7, "top": 2, "bottom": 3 },
                    "items": [
                        { "type": "text", "preset": { "type": "time", "format": "%H:%M" } }
                    ]
                },
                "widgets-end": {
                    "gap": 6,
                    "items": [
                        { "type": "ring", "preset": { "type": "cpu" } },
                        { "type": "tray", "icon-size": 22 }
                    ]
                }
            }]}"##,
        )
        .unwrap();

        for root in [kdl, json] {
            let WidgetConf::Dock(dock) = &root.widgets[0] else {
                panic!("Expected dock")
            };
            let start = &dock.widget.widgets_start;
            assert_eq!(start.gap, 12.0);
            assert_eq!(start.align, Align::BottomCenter);
            assert_eq!(start.separator_width, 2.0);
            assert_eq!(start.separator_margin, 8.0);
            assert_eq!(start.separator_radius, 1.0);
            assert_eq!(start.separator_color, parse_color("#11223344").unwrap());
            assert_eq!(
                start.margins,
                NumMargins {
                    left: 6,
                    right: 7,
                    top: 2,
                    bottom: 3,
                }
            );
            assert_eq!(start.items.len(), 1);
            assert!(matches!(start.items[0], BoxedWidget::Text(_)));

            let end = &dock.widget.widgets_end;
            assert_eq!(end.gap, 6.0);
            assert_eq!(end.align, Align::CenterCenter);
            assert_eq!(end.items.len(), 2);
            assert!(matches!(end.items[0], BoxedWidget::Ring(_)));
            assert!(matches!(end.items[1], BoxedWidget::Tray(_)));
        }
    }
}
