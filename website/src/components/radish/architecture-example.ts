export const counterSource = String.raw`use radish.{Element, Tree, button, column, row, text}

enum Msg : Clone { Decrement, Increment }

fn view(count: i64): Element<Msg> {
    column([
        text<Msg>("Count: {count}").key("count"),
        row([
            button("-").on_press(Msg.Decrement).key("down"),
            button("+").on_press(Msg.Increment).key("up"),
        ]).spacing(8.0),
    ]).padding(16.0)
}

fn main() {
    let mut scene = Tree<Msg>.new(320.0, 180.0)
    scene.rebuild(view(0))
    scene.layout()
    assert(scene.find_key("up").is_some())
}`;
