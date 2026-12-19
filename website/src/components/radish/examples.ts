import { existsSync, readFileSync } from 'node:fs';
import { basename, resolve } from 'node:path';

export interface RadishExampleGuide {
	label: string;
	/** Path relative to /radish/, for example "docs/forms/". */
	href: string;
}

interface RadishExampleDefinition {
	id: string;
	category: string;
	title: string;
	description: string;
	points: string[];
	sourceFile: string;
	captureFile: string;
	image: string;
	/** Optional dark-palette capture for the same app. */
	imageNight?: string;
	imageAlt: string;
	guide?: RadishExampleGuide;
}

export interface RadishExample extends RadishExampleDefinition {
    file: string;
    source: string;
}

const definitions: RadishExampleDefinition[] = [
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
		sourceFile: 'website/native-examples/radish-counter.ct',
		captureFile: 'website/native-examples/radish-capture.ct',
		image: 'counter-day.png',
		imageNight: 'counter-night.png',
		imageAlt:
			'The Carrot counter app in its light palette, showing count 6, minus and plus buttons, and a half-filled progress indicator.',
		guide: { label: 'Read the getting-started guide', href: 'docs/' },
	},
	{
		id: 'asset-studio',
		category: 'Rendering',
		title: 'Asset studio',
		description:
			'One named catalog loads a PNG illustration and a theme-tinted SVG icon. The simple run entry point uses the same view as these headless captures.',
		points: [
			'Assets are declared once and available before first paint',
			'The same SVG mask follows the light and dark foreground colors',
			'Bundle-relative lookup reports missing and invalid files',
		],
		sourceFile: 'packages/radish/examples/asset_gallery.ct',
		captureFile: 'packages/radish/examples/asset_gallery.ct',
		image: 'asset-studio-day.png',
		imageNight: 'asset-studio-night.png',
		imageAlt:
			'Radish Asset studio shows a pink sunset PNG next to a pulse-shaped SVG icon that uses the current theme foreground.',
		guide: { label: 'Load named images and icons', href: 'docs/desktop/#load-named-images-and-vector-icons' },
	},
	{
		id: 'sprite-editor',
		category: 'Creative tools',
		title: 'Sprite editor',
		description:
			'Paint a single-layer 32×32 sprite on a crisp zoomable canvas, step back one stroke at a time, and share the document as a PNG. It runs locally, without a service.',
		points: [
			'Brush, eraser and selectable palette on a pixel-aligned canvas',
			'A stroke is one undo operation, even when it crosses many pixels',
			'Explicit PNG import and export preserve every RGBA pixel',
		],
		sourceFile: 'packages/radish/examples/sprite-editor/src/main.ct',
		captureFile: 'packages/radish/examples/sprite-editor/src/main.ct',
		image: 'sprite-editor.png',
		imageAlt:
			'Offline sprite editor with a zoomed pixel canvas, color swatches, brush and eraser tools, and PNG file controls.',
		guide: { label: 'Draw with Radish', href: 'docs/rendering/' },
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
		sourceFile: 'website/native-examples/radish-profile.ct',
		captureFile: 'website/native-examples/radish-capture.ct',
		image: 'form.png',
		imageAlt:
			'A Radish profile form with the display name Alex, a Ready to save message, and a Save profile button.',
		guide: { label: 'Build typed forms', href: 'docs/forms/' },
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
		sourceFile: 'packages/radish/examples/filters.ct',
		captureFile: 'packages/radish/examples/filters.ct',
		image: 'filters.png',
		imageAlt:
			'A harvest planner showing five crops, with Ready to pick selected in a filter panel below the Filter crops button.',
		guide: { label: 'Style and inspect an app', href: 'docs/styling/' },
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
		sourceFile: 'packages/radish/examples/navigation.ct',
		captureFile: 'packages/radish/examples/navigation.ct',
		image: 'navigation.png',
		imageAlt:
			'Field Library shows the French Breakfast seed packet after returning from a preview, with the planting note preserved and Preview note focused.',
		guide: { label: 'Guide: navigate between screens', href: 'docs/#navigate-between-screens' },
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
		sourceFile: 'website/native-examples/radish-todo.ct',
		captureFile: 'website/native-examples/radish-capture.ct',
		image: 'tasks.png',
		imageAlt:
			'A Radish task list with one completed task, two unchecked tasks, and an Add task button.',
		guide: { label: 'Guide: drive and test a model', href: 'docs/testing/' },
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
		sourceFile: 'packages/radish/examples/undo_notice.ct',
		captureFile: 'packages/radish/examples/undo_notice.ct',
		image: 'undo-notice.png',
		imageAlt:
			'A market shortlist with two remaining tasks and a Task removed notice offering Undo and Dismiss.',
		guide: { label: 'Guide: style and inspect an application', href: 'docs/styling/' },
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
		sourceFile: 'packages/radish/examples/delivery_date.ct',
		captureFile: 'packages/radish/examples/delivery_date.ct',
		image: 'delivery-date.png',
		imageAlt:
			'Radish date dialog for December 2026. Early dates are disabled, and the focused delivery date is outlined.',
		guide: { label: 'Guide: typed controls and forms', href: 'docs/forms/' },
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
		sourceFile: 'packages/radish/examples/chart.ct',
		captureFile: 'website/native-examples/radish-capture.ct',
		image: 'chart.png',
		imageAlt:
			'Four light red bars at different heights, rendered on a dark radish-colored canvas.',
		guide: { label: 'Guide: rendering and custom widgets', href: 'docs/rendering/' },
	},
];

// This module is used only by the static generator and Node checks, never in
// the browser. Our website scripts can be run from the repo or website root.
const root = existsSync(resolve('website', 'package.json')) ? resolve('.') : resolve('..');
export const examples: RadishExample[] = definitions.map((example) => ({
    ...example,
    file: basename(example.sourceFile),
    source: readFileSync(resolve(root, example.sourceFile), 'utf8').replace(/\r\n/g, '\n'),
}));
