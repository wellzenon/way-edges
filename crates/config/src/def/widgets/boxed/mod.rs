pub mod button;
pub mod ring;
pub mod text;
pub mod tray;

use button::BoxedButtonConfig;
use knus::DecodeScalar;
use ring::RingConfig;
use schemars::JsonSchema;
use serde::Deserialize;
use text::TextConfig;
use tray::TrayConfig;

use crate::def::util::argv_str;

// =================================== ALIGN
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, DecodeScalar, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Align {
    #[default]
    TopLeft,
    TopCenter,
    TopRight,
    CenterLeft,
    CenterCenter,
    CenterRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

pub type AlignFuncPos = (f64, f64);
pub type AlignFuncGridBlockSize = (f64, f64);
pub type AlignFuncContentSize = (f64, f64);
pub type AlignFunc =
    Box<fn(AlignFuncPos, AlignFuncGridBlockSize, AlignFuncContentSize) -> AlignFuncPos>;

impl Align {
    pub fn to_func(self) -> AlignFunc {
        macro_rules! align_y {
            (T, $pos:expr, $size:expr, $content_size:expr) => {
                $pos.1
            };
            (C, $pos:expr, $size:expr, $content_size:expr) => {
                $pos.1 + ($size.1 - $content_size.1) / 2.
            };
            (B, $pos:expr, $size:expr, $content_size:expr) => {
                $pos.1 + ($size.1 - $content_size.1)
            };
        }

        macro_rules! align_x {
            (L, $pos:expr, $size:expr, $content_size:expr) => {
                $pos.0
            };
            (C, $pos:expr, $size:expr, $content_size:expr) => {
                $pos.0 + ($size.0 - $content_size.0) / 2.
            };
            (R, $pos:expr, $size:expr, $content_size:expr) => {
                $pos.0 + ($size.0 - $content_size.0)
            };
        }

        macro_rules! a {
            ($x:tt $y:tt) => {
                |pos, size, content_size| {
                    (
                        align_x!($x, pos, size, content_size),
                        align_y!($y, pos, size, content_size),
                    )
                }
            };
        }

        Box::new(match self {
            #[allow(unused)]
            Align::TopLeft => a!(L T),
            Align::TopCenter => a!(C T),
            Align::TopRight => a!(R T),
            Align::CenterLeft => a!(L C),
            Align::CenterCenter => a!(C C),
            Align::CenterRight => a!(R C),
            Align::BottomLeft => a!(L B),
            Align::BottomCenter => a!(C B),
            Align::BottomRight => a!(R B),
        })
    }
}

// =================================== BOXED WIDGETS
#[derive(Debug, Deserialize, JsonSchema, Clone)]
#[serde(rename_all = "kebab-case", tag = "type")]
pub enum BoxedWidget {
    Button(BoxedButtonConfig),
    Ring(RingConfig),
    Text(TextConfig),
    Tray(TrayConfig),
}

impl<S: knus::traits::ErrorSpan> knus::Decode<S> for BoxedWidget {
    fn decode_node(
        node: &knus::ast::SpannedNode<S>,
        ctx: &mut knus::decode::Context<S>,
    ) -> Result<Self, knus::errors::DecodeError<S>> {
        let widget = match argv_str(node, ctx)?.as_ref() {
            "button" => Self::Button(BoxedButtonConfig::decode_node(node, ctx)?),
            "ring" => Self::Ring(RingConfig::decode_node(node, ctx)?),
            "text" => Self::Text(TextConfig::decode_node(node, ctx)?),
            "tray" => Self::Tray(TrayConfig::decode_node(node, ctx)?),
            name => {
                return Err(knus::errors::DecodeError::unexpected(
                    &node.node_name,
                    "button, ring, text or tray",
                    format!("Unknown widget type: {name}"),
                ))
            }
        };
        Ok(widget)
    }
}
