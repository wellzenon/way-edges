use cosmic_text::{Color, FamilyOwned};
use knus::{Decode, DecodeScalar};
use schemars::JsonSchema;
use serde::Deserialize;
use util::color::parse_color;

use crate::def::shared::{
    color_translate, deserialize_family_owned, dt_family_owned, parse_family_owned, schema_color,
    schema_family_owned, NumMargins,
};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, DecodeScalar, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SearchPosition {
    #[default]
    Top,
    Bottom,
}

#[derive(Debug, Clone, Decode, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(deny_unknown_fields)]
pub struct SearchBarConfig {
    #[knus(child, default = dt_placeholder(), unwrap(argument))]
    #[serde(default = "dt_placeholder")]
    pub placeholder: String,

    #[knus(child, default = dt_search_height(), unwrap(argument))]
    #[serde(default = "dt_search_height")]
    pub height: f64,

    #[knus(child, default = dt_family_owned(), unwrap(argument, decode_with = parse_family_owned))]
    #[serde(default = "dt_family_owned")]
    #[serde(deserialize_with = "deserialize_family_owned")]
    #[schemars(schema_with = "schema_family_owned")]
    pub font_family: FamilyOwned,

    #[knus(child, default = dt_search_font_size(), unwrap(argument))]
    #[serde(default = "dt_search_font_size")]
    pub font_size: i32,

    #[knus(child, default = dt_search_fg_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_search_fg_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub fg_color: Color,

    #[knus(child, default = dt_search_placeholder_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_search_placeholder_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub placeholder_color: Color,

    #[knus(child, default = dt_search_bg_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_search_bg_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub bg_color: Color,

    #[knus(child, default = dt_search_border_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_search_border_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub border_color: Color,

    #[knus(child, default = dt_search_focus_border_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_search_focus_border_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub focus_border_color: Color,

    #[knus(child, default = dt_search_cursor_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_search_cursor_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub cursor_color: Color,

    #[knus(child, default = dt_search_border_width(), unwrap(argument))]
    #[serde(default = "dt_search_border_width")]
    pub border_width: f64,

    #[knus(child, default = dt_search_border_radius(), unwrap(argument))]
    #[serde(default = "dt_search_border_radius")]
    pub border_radius: f64,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub position: SearchPosition,
}

impl Default for SearchBarConfig {
    fn default() -> Self {
        Self {
            placeholder: dt_placeholder(),
            height: dt_search_height(),
            font_family: dt_family_owned(),
            font_size: dt_search_font_size(),
            fg_color: dt_search_fg_color(),
            placeholder_color: dt_search_placeholder_color(),
            bg_color: dt_search_bg_color(),
            border_color: dt_search_border_color(),
            focus_border_color: dt_search_focus_border_color(),
            cursor_color: dt_search_cursor_color(),
            border_width: dt_search_border_width(),
            border_radius: dt_search_border_radius(),
            position: SearchPosition::default(),
        }
    }
}

#[derive(Debug, Clone, Decode, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(deny_unknown_fields)]
pub struct AppMenuConfig {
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

    #[knus(child, default = dt_border_width(), unwrap(argument))]
    #[serde(default = "dt_border_width")]
    pub border_width: f64,

    #[knus(child, default = dt_border_radius(), unwrap(argument))]
    #[serde(default = "dt_border_radius")]
    pub border_radius: f64,

    #[knus(child, default = dt_margins())]
    #[serde(default = "dt_margins")]
    pub margins: NumMargins,

    #[knus(child, default = dt_gap(), unwrap(argument))]
    #[serde(default = "dt_gap")]
    pub gap: f64,

    #[knus(child, default = dt_columns(), unwrap(argument))]
    #[serde(default = "dt_columns")]
    pub columns: usize,

    #[knus(child, default = dt_visible_rows(), unwrap(argument))]
    #[serde(default = "dt_visible_rows")]
    pub visible_rows: usize,

    #[knus(child, default = dt_cell_width(), unwrap(argument))]
    #[serde(default = "dt_cell_width")]
    pub cell_width: f64,

    #[knus(child, default = dt_cell_height(), unwrap(argument))]
    #[serde(default = "dt_cell_height")]
    pub cell_height: f64,

    #[knus(child, default = dt_item_gap(), unwrap(argument))]
    #[serde(default = "dt_item_gap")]
    pub item_gap: f64,

    #[knus(child, default = dt_icon_size(), unwrap(argument))]
    #[serde(default = "dt_icon_size")]
    pub icon_size: f64,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub icon_theme: Option<String>,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub icon_fallback: Option<String>,

    #[knus(child, default = dt_family_owned(), unwrap(argument, decode_with = parse_family_owned))]
    #[serde(default = "dt_family_owned")]
    #[serde(deserialize_with = "deserialize_family_owned")]
    #[schemars(schema_with = "schema_family_owned")]
    pub font_family: FamilyOwned,

    #[knus(child, default = dt_font_size(), unwrap(argument))]
    #[serde(default = "dt_font_size")]
    pub font_size: i32,

    #[knus(child, default = dt_fg_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_fg_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub fg_color: Color,

    #[knus(child, default = dt_selected_fg_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_selected_fg_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub selected_fg_color: Color,

    #[knus(child, default = dt_item_bg_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_item_bg_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub item_bg_color: Color,

    #[knus(child, default = dt_item_hover_bg_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_item_hover_bg_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub item_hover_bg_color: Color,

    #[knus(child, default = dt_item_selected_bg_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_item_selected_bg_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub item_selected_bg_color: Color,

    #[knus(child, default = dt_item_border_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_item_border_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub item_border_color: Color,

    #[knus(child, default = dt_item_selected_border_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_item_selected_border_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub item_selected_border_color: Color,

    #[knus(child, default = dt_item_border_width(), unwrap(argument))]
    #[serde(default = "dt_item_border_width")]
    pub item_border_width: f64,

    #[knus(child, default = dt_item_border_radius(), unwrap(argument))]
    #[serde(default = "dt_item_border_radius")]
    pub item_border_radius: f64,

    #[knus(child, default = dt_scroll_step(), unwrap(argument))]
    #[serde(default = "dt_scroll_step")]
    pub scroll_step: f64,

    #[knus(child, default = dt_scrollbar_width(), unwrap(argument))]
    #[serde(default = "dt_scrollbar_width")]
    pub scrollbar_width: f64,

    #[knus(child, default = dt_scrollbar_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_scrollbar_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub scrollbar_color: Color,

    #[knus(child, default = dt_scrollbar_bg_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_scrollbar_bg_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub scrollbar_bg_color: Color,

    #[knus(child, default = dt_close_on_launch(), unwrap(argument))]
    #[serde(default = "dt_close_on_launch")]
    pub close_on_launch: bool,

    #[knus(child, default = dt_clear_search_on_close(), unwrap(argument))]
    #[serde(default = "dt_clear_search_on_close")]
    pub clear_search_on_close: bool,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub terminal: Option<String>,

    #[knus(child, default)]
    #[serde(default)]
    pub search: SearchBarConfig,
}

impl Default for AppMenuConfig {
    fn default() -> Self {
        Self {
            color: dt_color(),
            border_color: dt_border_color(),
            border_width: dt_border_width(),
            border_radius: dt_border_radius(),
            margins: dt_margins(),
            gap: dt_gap(),
            columns: dt_columns(),
            visible_rows: dt_visible_rows(),
            cell_width: dt_cell_width(),
            cell_height: dt_cell_height(),
            item_gap: dt_item_gap(),
            icon_size: dt_icon_size(),
            icon_theme: None,
            icon_fallback: None,
            font_family: dt_family_owned(),
            font_size: dt_font_size(),
            fg_color: dt_fg_color(),
            selected_fg_color: dt_selected_fg_color(),
            item_bg_color: dt_item_bg_color(),
            item_hover_bg_color: dt_item_hover_bg_color(),
            item_selected_bg_color: dt_item_selected_bg_color(),
            item_border_color: dt_item_border_color(),
            item_selected_border_color: dt_item_selected_border_color(),
            item_border_width: dt_item_border_width(),
            item_border_radius: dt_item_border_radius(),
            scroll_step: dt_scroll_step(),
            scrollbar_width: dt_scrollbar_width(),
            scrollbar_color: dt_scrollbar_color(),
            scrollbar_bg_color: dt_scrollbar_bg_color(),
            close_on_launch: dt_close_on_launch(),
            clear_search_on_close: dt_clear_search_on_close(),
            terminal: None,
            search: SearchBarConfig::default(),
        }
    }
}

fn dt_placeholder() -> String {
    "Search applications...".to_string()
}
fn dt_search_height() -> f64 {
    40.0
}
fn dt_search_font_size() -> i32 {
    16
}
fn dt_search_fg_color() -> Color {
    Color::rgba(240, 244, 250, 255)
}
fn dt_search_placeholder_color() -> Color {
    Color::rgba(148, 160, 178, 200)
}
fn dt_search_bg_color() -> Color {
    Color::rgba(255, 255, 255, 16)
}
fn dt_search_border_color() -> Color {
    Color::rgba(255, 255, 255, 32)
}
fn dt_search_focus_border_color() -> Color {
    Color::rgba(246, 193, 119, 200)
}
fn dt_search_cursor_color() -> Color {
    Color::rgba(246, 193, 119, 255)
}
fn dt_search_border_width() -> f64 {
    1.5
}
fn dt_search_border_radius() -> f64 {
    8.0
}

fn dt_color() -> Color {
    Color::rgba(16, 20, 27, 238)
}
fn dt_border_color() -> Color {
    Color::rgba(255, 255, 255, 28)
}
fn dt_border_width() -> f64 {
    1.0
}
fn dt_border_radius() -> f64 {
    12.0
}
fn dt_margins() -> NumMargins {
    NumMargins {
        left: 14,
        right: 14,
        top: 14,
        bottom: 14,
    }
}
fn dt_gap() -> f64 {
    12.0
}
fn dt_columns() -> usize {
    5
}
fn dt_visible_rows() -> usize {
    4
}
fn dt_cell_width() -> f64 {
    108.0
}
fn dt_cell_height() -> f64 {
    96.0
}
fn dt_item_gap() -> f64 {
    8.0
}
fn dt_icon_size() -> f64 {
    48.0
}
fn dt_font_size() -> i32 {
    13
}
fn dt_fg_color() -> Color {
    Color::rgba(210, 218, 230, 255)
}
fn dt_selected_fg_color() -> Color {
    Color::rgba(255, 248, 235, 255)
}
fn dt_item_bg_color() -> Color {
    Color::rgba(0, 0, 0, 0)
}
fn dt_item_hover_bg_color() -> Color {
    Color::rgba(255, 255, 255, 18)
}
fn dt_item_selected_bg_color() -> Color {
    Color::rgba(246, 193, 119, 36)
}
fn dt_item_border_color() -> Color {
    Color::rgba(0, 0, 0, 0)
}
fn dt_item_selected_border_color() -> Color {
    Color::rgba(246, 193, 119, 140)
}
fn dt_item_border_width() -> f64 {
    1.0
}
fn dt_item_border_radius() -> f64 {
    8.0
}
fn dt_scroll_step() -> f64 {
    48.0
}
fn dt_scrollbar_width() -> f64 {
    6.0
}
fn dt_scrollbar_color() -> Color {
    Color::rgba(255, 255, 255, 90)
}
fn dt_scrollbar_bg_color() -> Color {
    Color::rgba(255, 255, 255, 16)
}
fn dt_close_on_launch() -> bool {
    true
}
fn dt_clear_search_on_close() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::def::{parse_jsonc, parse_kdl, WidgetConf};

    #[test]
    fn decodes_app_menu_kdl_and_json() {
        let kdl = r##"
app-menu {
    namespace "app-drawer"
    edge "bottom"
    trigger-on-hover false
    close-on-unfocus true
    keyboard-interactivity "exclusive"
    columns 6
    visible-rows 4
    icon-size 44
    search {
        placeholder "Buscar apps..."
        position "bottom"
    }
}
"##;
        let root = parse_kdl(kdl).unwrap();
        let WidgetConf::AppMenu(am) = &root.widgets[0] else {
            panic!("Expected AppMenu");
        };
        assert_eq!(am.widget.columns, 6);
        assert_eq!(am.widget.visible_rows, 4);
        assert_eq!(am.widget.icon_size, 44.0);
        assert_eq!(am.widget.search.placeholder, "Buscar apps...");
        assert_eq!(am.widget.search.position, SearchPosition::Bottom);

        let json = r##"{
            "widgets": [{
                "type": "app-menu",
                "namespace": "app-drawer",
                "edge": "bottom",
                "trigger-on-hover": false,
                "columns": 4,
                "search": {"placeholder": "Find...", "position": "top"}
            }]
        }"##;
        let root_json = parse_jsonc(json).unwrap();
        let WidgetConf::AppMenu(am_json) = &root_json.widgets[0] else {
            panic!("Expected AppMenu");
        };
        assert_eq!(am_json.widget.columns, 4);
        assert_eq!(am_json.widget.search.placeholder, "Find...");
    }

    #[test]
    fn dock_with_menus_example_parses_cleanly() {
        let root = parse_kdl(include_str!(
            "../../../../../doc/config/dock-with-menus.kdl"
        ))
        .unwrap();
        assert_eq!(root.widgets.len(), 3);
        assert!(matches!(root.widgets[0], WidgetConf::Dock(_)));
        assert!(matches!(root.widgets[1], WidgetConf::AppMenu(_)));
        assert!(matches!(root.widgets[2], WidgetConf::WrapBox(_)));
    }
}
