use cosmic_text::{Color, FamilyOwned};
use knus::{Decode, DecodeScalar};
use schemars::JsonSchema;
use serde::Deserialize;
use util::color::parse_color;

use crate::def::shared::{
    color_translate, deserialize_family_owned, dt_family_owned, parse_family_owned, schema_color,
    schema_family_owned, Curve, KeyEventMap, NumMargins, WidgetAction,
};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, DecodeScalar, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum IconPosition {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
}

#[derive(Debug, Decode, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(deny_unknown_fields)]
pub struct BoxedButtonConfig {
    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub label: Option<String>,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub icon: Option<String>,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub icon_theme: Option<String>,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub icon_fallback: Option<String>,

    #[knus(child, default = dt_icon_size(), unwrap(argument))]
    #[serde(default = "dt_icon_size")]
    pub icon_size: f64,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub icon_position: IconPosition,

    #[knus(child, default = dt_gap(), unwrap(argument))]
    #[serde(default = "dt_gap")]
    pub gap: f64,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub width: Option<f64>,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub height: Option<f64>,

    #[knus(child, default = dt_margins())]
    #[serde(default = "dt_margins")]
    pub margins: NumMargins,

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

    #[knus(child, default = dt_hover_fg_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_hover_fg_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub hover_fg_color: Color,

    #[knus(child, default = dt_bg_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_bg_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub bg_color: Color,

    #[knus(child, default = dt_hover_bg_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_hover_bg_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub hover_bg_color: Color,

    #[knus(child, default = dt_active_bg_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_active_bg_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub active_bg_color: Color,

    #[knus(child, default = dt_border_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_border_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub border_color: Color,

    #[knus(child, default = dt_hover_border_color(), unwrap(argument, decode_with = parse_color))]
    #[serde(default = "dt_hover_border_color")]
    #[serde(deserialize_with = "color_translate")]
    #[schemars(schema_with = "schema_color")]
    pub hover_border_color: Color,

    #[knus(child, default = dt_border_width(), unwrap(argument))]
    #[serde(default = "dt_border_width")]
    pub border_width: f64,

    #[knus(child, default = dt_border_radius(), unwrap(argument))]
    #[serde(default = "dt_border_radius")]
    pub border_radius: f64,

    #[knus(child, default = dt_hover_transition_duration(), unwrap(argument))]
    #[serde(default = "dt_hover_transition_duration")]
    pub hover_transition_duration: u64,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub hover_animation_curve: Curve,

    #[knus(child)]
    #[serde(default)]
    pub action: Option<WidgetAction>,

    #[knus(child, default)]
    #[serde(default)]
    pub event_map: KeyEventMap,

    #[knus(child, default, unwrap(argument))]
    #[serde(default)]
    pub unpin_on_action: Option<bool>,
}

fn dt_icon_size() -> f64 {
    24.0
}
fn dt_gap() -> f64 {
    6.0
}
fn dt_margins() -> NumMargins {
    NumMargins {
        left: 10,
        right: 10,
        top: 8,
        bottom: 8,
    }
}
fn dt_font_size() -> i32 {
    14
}
fn dt_fg_color() -> Color {
    Color::rgba(220, 226, 236, 255)
}
fn dt_hover_fg_color() -> Color {
    Color::rgba(255, 255, 255, 255)
}
fn dt_bg_color() -> Color {
    Color::rgba(255, 255, 255, 10)
}
fn dt_hover_bg_color() -> Color {
    Color::rgba(255, 255, 255, 28)
}
fn dt_active_bg_color() -> Color {
    Color::rgba(255, 255, 255, 44)
}
fn dt_border_color() -> Color {
    Color::rgba(255, 255, 255, 20)
}
fn dt_hover_border_color() -> Color {
    Color::rgba(255, 255, 255, 55)
}
fn dt_border_width() -> f64 {
    1.0
}
fn dt_border_radius() -> f64 {
    8.0
}
fn dt_hover_transition_duration() -> u64 {
    140
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::def::{parse_jsonc, parse_kdl, widgets::boxed::BoxedWidget, WidgetConf};

    #[test]
    fn decodes_boxed_button_in_wrapbox_and_dock_kdl_and_json() {
        let kdl = r##"
wrap-box {
    namespace "power-menu"
    edge "bottom"
    pinnable
    trigger-on-hover false
    unpin-on "esc" "unfocus" "action"
    keyboard-interactivity "exclusive"
    item "button" {
        index 0 0
        icon "system-lock-screen"
        label "Lock"
        width 96
        height 84
        action "exec" "swaylock"
    }
    item "button" {
        index 0 1
        icon "view-app-grid"
        action "togglepin" "app-drawer"
        unpin-on-action false
    }
}
"##;
        let root = parse_kdl(kdl).unwrap();
        let WidgetConf::WrapBox(wb) = &root.widgets[0] else {
            panic!("Expected WrapBox");
        };
        assert!(!wb.common.trigger_on_hover);
        assert!(wb.common.unpin_on.esc);
        assert!(wb.common.unpin_on.unfocus);
        assert!(wb.common.unpin_on.action);
        assert_eq!(wb.widget.items.len(), 2);
        let BoxedWidget::Button(b0) = &wb.widget.items[0].widget else {
            panic!("Expected Button");
        };
        assert_eq!(b0.label.as_deref(), Some("Lock"));
        assert_eq!(b0.width, Some(96.0));
        assert_eq!(b0.action, Some(WidgetAction::Exec("swaylock".into())));
        let BoxedWidget::Button(b1) = &wb.widget.items[1].widget else {
            panic!("Expected Button");
        };
        assert_eq!(
            b1.action,
            Some(WidgetAction::TogglePin("app-drawer".into()))
        );
        assert_eq!(b1.unpin_on_action, Some(false));

        let json = r##"{
            "widgets": [{
                "type": "wrap-box",
                "namespace": "power-menu",
                "edge": "bottom",
                "pinnable": true,
                "trigger-on-hover": false,
                "unpin-on": ["esc", "unfocus", "action"],
                "items": [{
                    "type": "button",
                    "index": [0, 0],
                    "label": "Apps",
                    "action": {"type": "togglepin", "target": "app-drawer"}
                }]
            }]
        }"##;
        let root_json = parse_jsonc(json).unwrap();
        let WidgetConf::WrapBox(wb_json) = &root_json.widgets[0] else {
            panic!("Expected WrapBox");
        };
        assert!(wb_json.common.unpin_on.action);
        let BoxedWidget::Button(btn) = &wb_json.widget.items[0].widget else {
            panic!("Expected Button");
        };
        assert_eq!(
            btn.action,
            Some(WidgetAction::TogglePin("app-drawer".into()))
        );
    }
}
