mod outlook;

use crate::{
    wayland::app::WidgetBuilder,
    widgets::boxed::{
        grid::{builder::GrideBoxBuilder, GridBox},
        init_boxed_widget_with_options, BoxedWidgetCtxRc, BoxedWidgetGrid, BoxedWidgetRouter,
    },
};
use config::def::widgets::wrapbox::BoxConfig;
use outlook::{init_outlook, OutlookDraw};

use super::WidgetContext;

#[derive(Debug)]
pub struct BoxContext {
    grid_box: GridBox<BoxedWidgetCtxRc>,
    outlook_draw_conf: Box<dyn OutlookDraw>,
    router: BoxedWidgetRouter,
}

impl WidgetContext for BoxContext {
    fn redraw(&mut self) -> cairo::ImageSurface {
        let content = self.grid_box.draw(|ctx| ctx.borrow_mut().draw());
        self.outlook_draw_conf.draw(content)
    }

    fn on_mouse_event(
        &mut self,
        _: &crate::mouse_state::MouseStateData,
        event: crate::mouse_state::MouseEvent,
    ) -> bool {
        let grid_box = &self.grid_box;
        let outlook = self.outlook_draw_conf.as_ref();
        self.router
            .on_mouse_event(event, |pos| {
                let pos = outlook.translate_mouse_position(pos);
                grid_box
                    .match_item(pos)
                    .map(|(widget, local_pos)| (widget.clone(), local_pos))
            })
            .redraw
    }
}

pub fn init_widget(builder: &mut WidgetBuilder, w_conf: BoxConfig) -> impl WidgetContext {
    let outlook_draw_conf = init_outlook(
        &w_conf.outlook,
        builder.common_config.edge,
        builder.common_config.offset,
    );
    let grid_box = init_boxed_widgets(builder, w_conf);

    BoxContext {
        grid_box,
        outlook_draw_conf,
        router: BoxedWidgetRouter::new(),
    }
}

fn init_boxed_widgets(window: &mut WidgetBuilder, mut box_conf: BoxConfig) -> BoxedWidgetGrid {
    let mut builder = GrideBoxBuilder::<BoxedWidgetCtxRc>::new();
    let close_on_action = box_conf.close_on_action;
    let ws = std::mem::take(&mut box_conf.items);

    ws.into_iter().for_each(|w| {
        let boxed_widget_context =
            init_boxed_widget_with_options(window, w.widget, close_on_action);
        builder.add(boxed_widget_context, (w.index[0], w.index[1]));
    });

    builder.build(box_conf.gap, box_conf.align)
}
