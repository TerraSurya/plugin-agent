//! Keyboard access for buttons. Iced's stock button handles pointer input only.
use iced::advanced::{
    Clipboard, Layout, Renderer as _, Shell, Widget, layout, mouse, overlay, renderer,
    widget::{Id, Operation, Tree, operation::Focusable, tree},
};
use iced::keyboard::{Event::KeyPressed, Key::Named, key::Named as Key};
use iced::widget::{Button, button as native};
use iced::{Border, Element, Event, Length, Padding, Rectangle, Renderer, Size, Theme, Vector};

pub fn button<'a, M: Clone + 'a>(content: impl Into<Element<'a, M>>) -> KeyButton<'a, M> {
    KeyButton {
        inner: native(content),
        id: None,
        action: None,
        tab: None,
    }
}

pub struct KeyButton<'a, M> {
    inner: Button<'a, M>,
    id: Option<Id>,
    action: Option<M>,
    tab: Option<fn(bool) -> M>,
}

impl<'a, M: Clone + 'a> KeyButton<'a, M> {
    pub fn id(mut self, id: &'static str) -> Self {
        self.id = Some(Id::new(id));
        self
    }
    pub fn tab(mut self, cycle: fn(bool) -> M) -> Self {
        self.tab = Some(cycle);
        self
    }
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.inner = self.inner.width(width);
        self
    }
    pub fn padding(mut self, padding: impl Into<Padding>) -> Self {
        self.inner = self.inner.padding(padding);
        self
    }
    pub fn style(mut self, f: impl Fn(&Theme, native::Status) -> native::Style + 'a) -> Self {
        self.inner = self.inner.style(f);
        self
    }
    pub fn on_press(self, msg: M) -> Self {
        self.on_press_maybe(Some(msg))
    }
    pub fn on_press_maybe(mut self, msg: Option<M>) -> Self {
        self.inner = self.inner.on_press_maybe(msg.clone());
        self.action = msg;
        self
    }
}

#[derive(Default)]
struct Focus(bool);
impl Focusable for Focus {
    fn is_focused(&self) -> bool {
        self.0
    }
    fn focus(&mut self) {
        self.0 = true
    }
    fn unfocus(&mut self) {
        self.0 = false
    }
}

struct Target<'a, M> {
    child: Element<'a, M>,
    action: M,
    id: Option<Id>,
    tab: Option<fn(bool) -> M>,
}
impl<'a, M: Clone + 'a> From<KeyButton<'a, M>> for Element<'a, M> {
    fn from(b: KeyButton<'a, M>) -> Self {
        let child = b.inner.into();
        match b.action {
            Some(action) => Element::new(Target {
                child,
                action,
                id: b.id,
                tab: b.tab,
            }),
            None => child,
        }
    }
}
impl<M: Clone> Widget<M, Theme, Renderer> for Target<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Focus>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(Focus::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.child)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.child))
    }
    fn size(&self) -> Size<Length> {
        self.child.as_widget().size()
    }
    fn layout(&mut self, tree: &mut Tree, r: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.child
            .as_widget_mut()
            .layout(&mut tree.children[0], r, limits)
    }
    fn operate(&mut self, tree: &mut Tree, l: Layout<'_>, _: &Renderer, op: &mut dyn Operation) {
        op.focusable(
            self.id.as_ref(),
            l.bounds(),
            tree.state.downcast_mut::<Focus>(),
        )
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        l: Layout<'_>,
        cursor: mouse::Cursor,
        r: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        let focus = tree.state.downcast_mut::<Focus>();
        if matches!(event, Event::Mouse(mouse::Event::ButtonPressed(_))) {
            focus.unfocus();
        }
        if focus.0
            && let Event::Keyboard(KeyPressed {
                key: Named(key),
                modifiers,
                repeat,
                ..
            }) = event
            && modifiers.is_empty()
        {
            if matches!(key, Key::Enter | Key::Space) && !repeat {
                shell.publish(self.action.clone());
                shell.capture_event();
                return;
            }
            if let Some(cycle) = self.tab
                && matches!(key, Key::ArrowLeft | Key::ArrowRight)
            {
                shell.publish(cycle(*key == Key::ArrowLeft));
                shell.capture_event();
            }
        }
        self.child.as_widget_mut().update(
            &mut tree.children[0],
            event,
            l,
            cursor,
            r,
            clipboard,
            shell,
            viewport,
        );
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        l: Layout<'_>,
        c: mouse::Cursor,
        v: &Rectangle,
        r: &Renderer,
    ) -> mouse::Interaction {
        self.child
            .as_widget()
            .mouse_interaction(&tree.children[0], l, c, v, r)
    }
    fn draw(
        &self,
        tree: &Tree,
        r: &mut Renderer,
        t: &Theme,
        s: &renderer::Style,
        l: Layout<'_>,
        c: mouse::Cursor,
        v: &Rectangle,
    ) {
        self.child
            .as_widget()
            .draw(&tree.children[0], r, t, s, l, c, v);
        if tree.state.downcast_ref::<Focus>().0 {
            r.fill_quad(
                renderer::Quad {
                    bounds: l.bounds(),
                    border: Border {
                        width: 2.,
                        radius: 6.into(),
                        color: crate::theme::palette().link_blue,
                    },
                    ..Default::default()
                },
                iced::Color::TRANSPARENT,
            );
        }
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        l: Layout<'b>,
        r: &Renderer,
        v: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, M, Theme, Renderer>> {
        self.child
            .as_widget_mut()
            .overlay(&mut tree.children[0], l, r, v, translation)
    }
}

// Restrict Tab to a temporary pane or modal, then reveal the new target inside
// its nearest named scroll region. Coordinates here are before scrolling.
use crate::state::Message;
use iced::advanced::widget::{
    operate,
    operation::{self, Outcome, Scrollable, scrollable},
};

pub fn cycle(reverse: bool, scope: Option<&'static str>) -> iced::Task<Message> {
    let move_focus: Box<dyn Operation<Message>> = if reverse {
        Box::new(operation::focusable::focus_previous())
    } else {
        Box::new(operation::focusable::focus_next())
    };
    let task = if let Some(name) = scope {
        operate(operation::scope(Id::new(name), move_focus))
    } else {
        operate(move_focus)
    };
    task.chain(operate(Reveal::default()))
}

#[derive(Default)]
struct Reveal {
    viewport: Option<(Id, Rectangle, f32)>,
    target: Option<(Id, f32)>,
}
impl Operation<Message> for Reveal {
    fn scrollable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        _: Rectangle,
        translation: Vector,
        _: &mut dyn Scrollable,
    ) {
        self.viewport = id.map(|id| (id.clone(), bounds, translation.y));
    }
    fn traverse(&mut self, visit: &mut dyn FnMut(&mut dyn Operation<Message>)) {
        let parent = self.viewport.clone();
        visit(self);
        self.viewport = parent;
    }
    fn focusable(&mut self, _: Option<&Id>, bounds: Rectangle, focus: &mut dyn Focusable) {
        if focus.is_focused()
            && let Some((id, view, y)) = &self.viewport
            && bounds.x >= view.x
            && bounds.x < view.x + view.width
        {
            let top = bounds.y - view.y;
            let bottom = top + bounds.height - view.height;
            if top < *y {
                self.target = Some((id.clone(), top.max(0.)))
            } else if bottom > *y {
                self.target = Some((id.clone(), bottom))
            }
        }
    }
    fn finish(&self) -> Outcome<Message> {
        match &self.target {
            Some((id, y)) => Outcome::Chain(Box::new(scrollable::scroll_to(
                id.clone(),
                scrollable::AbsoluteOffset {
                    x: None,
                    y: Some(*y),
                },
            ))),
            None => Outcome::None,
        }
    }
}
