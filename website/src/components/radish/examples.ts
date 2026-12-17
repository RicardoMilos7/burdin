export interface RadishExampleGuide {
	label: string;
	/** Path relative to /radish/, for example "docs/forms/". */
	href: string;
}

export interface RadishExample {
	id: string;
	category: string;
	title: string;
	description: string;
	points: string[];
	file: string;
	image: string;
	/** Optional dark-palette capture for the same app. */
	imageNight?: string;
	imageAlt: string;
	guide?: RadishExampleGuide;
	source: string;
}

const raw = String.raw;

export const examples: RadishExample[] = [
	{
		id: 'counter',
		category: 'Getting started',
		title: 'Counter',
		description:
			'One owned model, a typed message enum and a pure view. The same app runs in a native desktop window or inside a headless test.',
		points: [
			'Messages describe intent instead of mutating the tree',
			'Stable keys preserve widget identity across frames',
			'Native desktop runner needs no JavaScript bridge',
		],
		file: 'radish-counter.ct',
		image: 'counter-day.png',
		imageNight: 'counter-night.png',
		imageAlt:
			'The Carrot counter app in its light palette, showing count 6, minus and plus buttons, and a half-filled progress indicator.',
		guide: { label: 'Read the getting-started guide', href: 'docs/' },
		source: raw`
use radish.{App, Element, button, column, row, run, text}

enum Msg : Clone { Decrement, Increment }

struct Counter { count: i64 }

Counter : App<Msg> {
    fn view(&self): Element<Msg> {
        column([
            text<Msg>("Count: {self.count}").key("count"),
            row([
                button("-").on_press(Msg.Decrement).key("down"),
                button("+").on_press(Msg.Increment).key("up"),
            ]).spacing(8.0),
        ]).padding(16.0)
    }

    fn update(&mut self, msg: Msg) {
        match msg {
            Msg.Decrement => self.count -= 1,
            Msg.Increment => self.count += 1,
        }
    }
}

fn main(): Result<()> {
    run<Counter, Msg>(Counter { count: 0 }, "Radish counter", 360, 240)
}
`.trim(),
	},
	{
		id: 'form-validation',
		category: 'Forms & inputs',
		title: 'Typed form validation',
		description:
			'Keep an editable draft and explain invalid input on submit. The error stays attached to the field and is mirrored by a keyed live region.',
		points: [
			'Validation never steals focus or rewrites the draft',
			'Accessible name, hint and error travel with the field',
			'A headless Driver test drives real typing and clicks',
		],
		file: 'profile.ct',
		image: 'form.png',
		imageAlt:
			'A Radish profile form with the display name Alex, a Ready to save message, and a Save profile button.',
		guide: { label: 'Build typed forms', href: 'docs/forms/' },
		source: raw`
use radish.{App, Element, button, column, run, text, text_input}

enum Msg : Clone { Edit(String), Save }

struct Profile {
    draft: String,
    saved: String,
    invalid: bool,
}

Profile : App<Msg> {
    fn view(&self): Element<Msg> {
        let detail = if self.invalid { "Enter a display name." } else { "" }
        let status = if self.saved.is_empty() {
            String.from("Not saved yet")
        } else {
            format("Saved as {self.saved}")
        }
        column([
            text_input<Msg>(self.draft.as_str(), "e.g. Alex")
                .key("name")
                .named("Display name")
                .tooltip("Shown on packing labels.")
                .validation_error(detail)
                .on_input(Msg.Edit),
            text<Msg>(detail).key("name-error").live_region(self.invalid),
            text<Msg>(status.as_str()).key("status"),
            button("Save").on_press(Msg.Save).key("save"),
        ]).padding(16.0).spacing(8.0)
    }

    fn update(&mut self, message: Msg) {
        match message {
            Msg.Edit(value) => {
                self.draft = value
                self.invalid = false
            }
            Msg.Save => {
                self.invalid = self.draft.as_str().trim().is_empty()
                if !self.invalid {
                    self.saved = self.draft.as_str().trim().to_string()
                }
            }
        }
    }
}

fn main(): Result<()> {
    let profile = Profile { draft: String.new(), saved: String.new(), invalid: false }
    run<Profile, Msg>(profile, "Profile form", 420, 260)
}
`.trim(),
	},
	{
		id: 'layout-and-styling',
		category: 'Layout & styling',
		title: 'Layout and reusable styles',
		description:
			'Compose rows and columns, then override only the states a control needs. Hover, pressed and focus colors are part of the same local Style.',
		points: [
			'Flex-like column and row builders with spacing',
			'Local Style overrides inherit everything else from the theme',
			'Radio controls and buttons share one explicit focus ring',
		],
		file: 'filters.ct',
		image: 'filters.png',
		imageAlt:
			'A harvest planner showing five crops, with Ready to pick selected in a filter panel below the Filter crops button.',
		guide: { label: 'Style and inspect an app', href: 'docs/styling/' },
		source: raw`
use radish.{Align, App, Element, Kind, Popover, Style, button, column, radio, row, run, text}

enum Stage : Copy, Clone, Eq {
    All,
    Ready,
    Growing,
    Planned,
}

Stage {
    fn label(self): str {
        match self {
            Stage.All => "All crops",
            Stage.Ready => "Ready to pick",
            Stage.Growing => "Growing",
            Stage.Planned => "Planned",
        }
    }
}

enum Msg : Clone {
    Open,
    Select(Stage),
    Cancel,
    Apply,
}

struct Filters {
    open: bool,
    draft: Stage,
    applied: Stage,
}

fn label(title: str, size: f64, color: u32): Element<Msg> {
    let mut style = Style.new().foreground(color)
    style.font_size = size
    text<Msg>(title).styled(style)
}

fn action(title: str, message: Msg): Element<Msg> {
    let mut style = Style.new().background(0xb42046ff).foreground(0xffffffff).rounded(9.0)
    style.hover = Option.Some(0x971b3dff)
    style.active = Option.Some(0x71112dff)
    button(title).on_press(message).height(40.0).styled(style)
}

fn filters(selected: Stage): Element<Msg> {
    let mut body = column([label("Harvest stage", 20.0, 0x33232bff)]).spacing(10.0).align_children(Align.Stretch)
    for stage in [Stage.All, Stage.Ready, Stage.Growing, Stage.Planned] {
        let mut style = Style.new().background(0xb42046ff).foreground(0x33232bff)
        style.hover = Option.Some(0xce2956ff)
        style.active = Option.Some(0x971b3dff)
        style.focus = Option.Some(0x6d102fff)
        let option = radio(stage.label(), stage == selected)
            .on_press(Msg.Select(stage))
            .key(stage.label())
            .height(30.0)
            .styled(style)
        body = body.child(option)
    }
    let mut secondary = Style.new().background(0xf6edf0ff).foreground(0x771a39ff).rounded(9.0)
    secondary.hover = Option.Some(0xefdce2ff)
    secondary.active = Option.Some(0xe8ced8ff)
    let buttons = row([
        button("Cancel").on_press(Msg.Cancel).key("cancel").height(40.0).styled(secondary).grow(),
        action("Apply", Msg.Apply).key("apply").grow(),
    ]).spacing(10.0)
    Popover
        .new("filter")
        .align(Align.End)
        .gap(10.0)
        .show(body.child(buttons).width(224.0), Msg.Cancel)
        .named("Filter by harvest stage")
        .padding(20.0)
        .styled(Style.new().background(0xffffffff).rounded(14.0))
}

Filters : App<Msg> {
    fn view(&self): Element<Msg> {
        let mut layers = List<Element<Msg>>.new()
        let active = format("Showing: {self.applied.label()}")
        layers.push(
            column([
                label("Harvest planner", 28.0, 0x33232bff),
                text<Msg>(active.as_str()).key("active"),
                action("Filter crops", Msg.Open).key("filter"),
            ]).padding(24.0).spacing(12.0),
        )
        if self.open {
            layers.push(filters(self.draft))
        }
        Element<Msg>.group(Kind.Stack, layers)
    }

    fn update(&mut self, msg: Msg) {
        match msg {
            Msg.Open => {
                self.draft = self.applied
                self.open = true
            }
            Msg.Select(stage) => self.draft = stage,
            Msg.Cancel => self.open = false,
            Msg.Apply => {
                self.applied = self.draft
                self.open = false
            }
        }
    }
}

fn main(): Result<()> {
    let model = Filters { open: false, draft: Stage.All, applied: Stage.All }
    run<Filters, Msg>(model, "Harvest filters", 520, 420)
}
`.trim(),
	},
	{
		id: 'screen-stack',
		category: 'Navigation',
		title: 'Navigate between screens',
		description:
			'Put routes in a ScreenStack and build only the active screen. Pushing Preview keeps the draft in the model and returning restores focus.',
		points: [
			'push, replace, back and reset share one typed history',
			'Stale messages from earlier visits are rejected by accept',
			'Alt + Left maps to Back without extra browser routing',
		],
		file: 'screen_stack.ct',
		image: 'navigation.png',
		imageAlt:
			'Field Library shows the French Breakfast seed packet after returning from a preview, with the planting note preserved and Preview note focused.',
		guide: { label: 'Guide: navigate between screens', href: 'docs/#navigate-between-screens' },
		source: raw`
use radish.{App, Element, ScreenMessage, ScreenStack, button, column, run, text, text_input}

enum Page : Copy, Clone { Edit, Preview }
enum Action : Clone { Write(String), Preview, Back }
struct Editor { pages: ScreenStack<Page>, draft: String }

Editor : App<ScreenMessage<Action>> {
    fn view(&self): Element<ScreenMessage<Action>> {
        let content = match self.pages.state {
            Page.Edit => column([
                text_input<Action>(self.draft.as_str(), "Write a note...").key("draft").on_input(Action.Write),
                button("Preview").on_press(Action.Preview).key("show"),
            ]).padding(16.0).spacing(8.0),
            Page.Preview => column([
                text<Action>(self.draft.as_str()).key("preview"),
                button("Back to draft").on_press(Action.Back).key("return"),
            ]).padding(16.0).spacing(8.0),
        }
        self.pages.view(content, Action.Back)
    }

    fn update(&mut self, incoming: ScreenMessage<Action>) {
        let message = self.pages.accept(incoming) orelse return
        match message {
            Action.Write(value) => { self.draft = value }
            Action.Preview => { let _ = self.pages.push(Page.Preview, "show") }
            Action.Back => { let _ = self.pages.back() }
        }
    }
}

fn main(): Result<()> {
    let model = Editor { pages: ScreenStack<Page>.new(Page.Edit, 8), draft: String.from("Plant in April") }
    run<Editor, ScreenMessage<Action>>(model, "Screen stack", 420, 240)
}
`.trim(),
	},
	{
		id: 'persisted-tasks',
		category: 'State & tasks',
		title: 'Persisted task list',
		description:
			'A serializable task model rendered with checkboxes. Toggling a row updates the model, and the same list round-trips through JSON on disk.',
		points: [
			'Serialize and Deserialize keep model data portable',
			'Each checkbox uses its item ID as a stable key',
			'The headless test verifies state and persistence together',
		],
		file: 'todo.ct',
		image: 'tasks.png',
		imageAlt:
			'A Radish task list with one completed task, two unchecked tasks, and an Add task button.',
		guide: { label: 'Guide: drive and test a model', href: 'docs/testing/' },
		source: raw`
use radish.{App, Element, Kind, checkbox, run, text}

struct Item : Serialize, Deserialize {
    id: i64,
    name: String,
    done: bool,
}

enum Msg : Clone {
    Toggle(i64),
}

struct Todo {
    items: List<Item>,
}

Todo : App<Msg> {
    fn view(&self): Element<Msg> {
        let mut rows = List<Element<Msg>>.new()
        rows.push(text<Msg>("Tasks"))
        for item in self.items {
            let key = format("task-{item.id}")
            let row = checkbox(item.name.as_str(), item.done).on_press(Msg.Toggle(item.id)).key(key.as_str())
            rows.push(row)
        }
        Element<Msg>.group(Kind.Column, rows).padding(16.0).spacing(8.0)
    }

    fn update(&mut self, message: Msg) {
        let id = match message {
            Msg.Toggle(id) => id,
        }
        for i in 0..self.items.len() {
            if self.items[i].id == id {
                self.items[i].done = !self.items[i].done
            }
        }
    }
}

fn main(): Result<()> {
    let mut items = List<Item>.new()
    items.push(Item { id: 1, name: String.from("Test UI"), done: true })
    items.push(Item { id: 2, name: String.from("Write guide"), done: false })
    items.push(Item { id: 3, name: String.from("Ship desktop build"), done: false })
    run<Todo, Msg>(Todo { items }, "Tasks", 380, 260)
}
`.trim(),
	},
	{
		id: 'undo-notices',
		category: 'Effects & notices',
		title: 'Undo without a dialog',
		description:
			'Removing a task pushes an in-window Notice with an owned undo snapshot. Activating Undo restores the task at its original index.',
		points: [
			'NoticeQueue keeps transient actions inside the window',
			'The undo payload lives in the model, not in a closure',
			'Short windows keep every notice reachable by keyboard',
		],
		file: 'undo_notice.ct',
		image: 'undo-notice.png',
		imageAlt:
			'A market shortlist with two remaining tasks and a Task removed notice offering Undo and Dismiss.',
		guide: { label: 'Guide: style and inspect an application', href: 'docs/styling/' },
		source: raw`
use radish.{
    Align,
    App,
    Element,
    Kind,
    Notice,
    NoticeEvent,
    NoticeQueue,
    Style,
    Theme,
    button,
    column,
    row,
    run,
    scroll,
    text,
}

struct Task {
    id: i32,
    name: String,
}

struct Undo {
    at: usize,
    task: Task,
}

enum Msg : Clone {
    Remove(i32),
    Notice(NoticeEvent),
}

struct Model {
    tasks: List<Task>,
    notices: NoticeQueue<Undo>,
    theme: Theme,
}

Model {
    fn new(): Model {
        let mut tasks = List<Task>.new()
        tasks.push(Task { id: 1, name: "Pick the first carrots".to_string() })
        tasks.push(Task { id: 2, name: "Wash the radishes".to_string() })
        tasks.push(Task { id: 3, name: "Label the market crates".to_string() })
        Model { tasks, notices: NoticeQueue<Undo>.new(4), theme: Theme.light() }
    }
}

Model : App<Msg> {
    fn view(&self): Element<Msg> {
        let mut rows = List<Element<Msg>>.new()
        if self.tasks.is_empty() {
            rows.push(text<Msg>("No tasks are left. Active notices can still undo a removal."))
        }
        for task in self.tasks {
            let label = format("Remove {}", task.name)
            let key = format("remove-{}", task.id)
            rows.push(row([
                    text<Msg>(task.name.as_str()).grow(),
                    button("Remove").on_press(Msg.Remove(task.id)).key(key.as_str()).named(label.as_str()),
                ]).spacing(10.0).height(44.0).align_children(Align.Center))
        }
        let mut headline = Style.new()
        headline.font_size = 32.0
        let cards = self.notices.view(self.theme, Msg.Notice).key("notices")
        column([
            text<Msg>("Market shortlist").styled(headline).height(44.0),
            text<Msg>("Changes stay in the window. Use Undo to restore a task.").height(28.0),
            scroll(cards).pointer_children_only(),
            Element<Msg>.group(Kind.Column, rows).spacing(8.0).align_children(Align.Stretch),
        ]).padding(36.0).spacing(10.0).align_children(Align.Stretch)
    }

    fn update(&mut self, message: Msg) {
        match message {
            Msg.Remove(id) => {
                for i in 0..self.tasks.len() {
                    if self.tasks[i].id == id {
                        let task = self.tasks.remove(i)
                        let _ = self.notices.enqueue(
                            0,
                            Notice<Undo>.new("Task removed").with_action("Undo", Undo { at: i, task }),
                        )
                        break
                    }
                }
            }
            Msg.Notice(NoticeEvent.Activate(id)) => {
                if let Option.Some(undo) = self.notices.activate(id) {
                    let position = undo.at.min(self.tasks.len())
                    self.tasks.insert(position, undo.task)
                }
            }
            Msg.Notice(NoticeEvent.Dismiss(id)) => {
                let _ = self.notices.dismiss(id)
            }
        }
    }
}

fn main(): Result<()> {
    run<Model, Msg>(Model.new(), "Market shortlist", 560, 380)
}
`.trim(),
	},
	{
		id: 'delivery-calendar',
		category: 'Desktop & inputs',
		title: 'Typed calendar input',
		description:
			'A DatePicker keeps its own popup, keyboard grid and draft text. The app only sees committed civil dates and can still capture the view headlessly.',
		points: [
			'DatePicker composes into any Element tree',
			'Popup layers are declared by the app as stack children',
			'A PNG capture path shares the same model and driver',
		],
		file: 'delivery_date.ct',
		image: 'delivery-date.png',
		imageAlt:
			'Radish date dialog for December 2026. Early dates are disabled, and the focused delivery date is outlined.',
		guide: { label: 'Guide: typed controls and forms', href: 'docs/forms/' },
		source: raw`
use datetime.Date
use radish.{Align, App, DateChange, DateEvent, DatePicker, Element, Kind, Style, column, run, text}

struct Delivery {
    picker: DatePicker,
    confirmation: String,
}

Delivery : App<DateEvent> {
    fn view(&self): Element<DateEvent> {
        let field = self.picker.field("Delivery date", |event| event)
        let mut title = Style.new()
        title.font_size = 30.0
        let content = column([
            text<DateEvent>("Schedule a delivery").styled(title).height(44.0),
            text<DateEvent>("Enter YYYY-MM-DD or choose a day from the calendar."),
            field,
            text<DateEvent>(self.confirmation.as_str()).live_region().key("confirmation"),
        ]).padding(28.0).spacing(12.0).align_children(Align.Stretch)
        let mut layers = List<Element<DateEvent>>.new()
        layers.push(content)
        if let Option.Some(popup) = self.picker.popup("Choose a delivery date", |event| event) {
            layers.push(popup)
        }
        Element<DateEvent>.group(Kind.Stack, layers).align_children(Align.Center)
    }

    fn update(&mut self, message: DateEvent) {
        if let DateChange.Committed(value) = self.picker.update(message) {
            self.confirmation = match value {
                Option.Some(date) => format("Delivery saved for {date}"),
                Option.None => String.from("No delivery date selected"),
            }
        }
    }
}

fn main(): Result<()> {
    let day = Date.new(2026, 12, 17)?
    let min = Date.new(2026, 12, 14)?
    let max = Date.new(2027, 1, 21)?
    let model = Delivery {
        picker: DatePicker.new(day, Option.Some(day), Option.Some(min), Option.Some(max))?,
        confirmation: String.from("Delivery saved for 2026-12-17"),
    }
    run<Delivery, DateEvent>(model, "Radish - Delivery", 740, 460)
}
`.trim(),
	},
	{
		id: 'chart-canvas',
		category: 'Rendering',
		title: 'Chart canvas without a window',
		description:
			'Draw bars into a DisplayList and paint it with the software renderer. The test checks exact pixels and proves the second frame keeps existing damage empty.',
		points: [
			'DisplayList primitives are clipped and scaled by the renderer',
			'Software rendering runs with no GPU driver or display server',
			'Damage tracking skips work when the scene has not changed',
		],
		file: 'chart.ct',
		image: 'chart.png',
		imageAlt:
			'Four light red bars at different heights, rendered on a dark radish-colored canvas.',
		guide: { label: 'Guide: rendering and custom widgets', href: 'docs/rendering/' },
		source: raw`
use graphics.Rgba
use radish.{DisplayList, Software}

fn draw(values: [u32]): DisplayList {
    let mut list = DisplayList.new(60, 32, 0x182439ff)
    list.rect(2.0, 27.0, 56.0, 1.0, 0.0, 0x9caec9ff)
    for i in 0..values.len() {
        let bar = values[i].min(24) as f64
        list.rect(4.0 + (i as f64) * 14.0, 27.0 - bar, 10.0, bar, 1.0, 0x7cc4ffff)
    }
    list
}

fn main() {
    let values: [u32; 4] = [8, 14, 20, 4]
    let mut canvas = Software.new()
    canvas.paint(draw(values[0..values.len()]))
    let image = canvas.image().unwrap()
    assert_eq(image.get_pixel(8, 23).unwrap(), Rgba.rgb(124, 196, 255))
    assert_eq(image.get_pixel(8, 10).unwrap(), Rgba.rgb(24, 36, 57))
    assert_eq(image.get_pixel(36, 10).unwrap(), Rgba.rgb(124, 196, 255))
    canvas.paint(draw(values[0..values.len()]))
    assert(canvas.stats.damage.empty())
}
`.trim(),
	},
];
