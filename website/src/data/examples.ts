// The examples shown on the site. Each program and its expected output are imported from the files the checker
// runs (`examples/*.ct` and `examples/*.out`), so a page can only show output the compiler actually produced.

import fizzbuzzSource from '../../examples/fizzbuzz.ct?raw';
import fizzbuzzOutput from '../../examples/fizzbuzz.out?raw';
import fibonacciSource from '../../examples/fibonacci.ct?raw';
import fibonacciOutput from '../../examples/fibonacci.out?raw';
import shapesSource from '../../examples/shapes.ct?raw';
import shapesOutput from '../../examples/shapes.out?raw';
import rpnSource from '../../examples/rpn-calculator.ct?raw';
import rpnOutput from '../../examples/rpn-calculator.out?raw';
import stackSource from '../../examples/linked-stack.ct?raw';
import stackOutput from '../../examples/linked-stack.out?raw';
import treeSource from '../../examples/binary-tree.ct?raw';
import treeOutput from '../../examples/binary-tree.out?raw';
import bankSource from '../../examples/bank-errors.ct?raw';
import bankOutput from '../../examples/bank-errors.out?raw';
import wordSource from '../../examples/word-count.ct?raw';
import wordOutput from '../../examples/word-count.out?raw';
import wordInput from '../../examples/word-count.in?raw';
import tasksSource from '../../examples/tasks-and-channels.ct?raw';
import tasksOutput from '../../examples/tasks-and-channels.out?raw';
import jsonConfigSource from '../../examples/json-config.ct?raw';
import jsonConfigOutput from '../../examples/json-config.out?raw';
import selectSource from '../../examples/select-and-threads.ct?raw';
import selectOutput from '../../examples/select-and-threads.out?raw';
import cInteropSource from '../../examples/c-interop.ct?raw';
import cInteropOutput from '../../examples/c-interop.out?raw';
import cliArgsSource from '../../examples/cli-args.ct?raw';
import cliArgsOutput from '../../examples/cli-args.out?raw';
import scopedThreadsSource from '../../examples/scoped-threads.ct?raw';
import scopedThreadsOutput from '../../examples/scoped-threads.out?raw';

export interface Example {
	/** The page slug under /examples/. */
	slug: string;
	title: string;
	description: string;
	/** Short labels for the features the program shows. */
	features: string[];
	/** The file name the program is saved as, used in the run command. */
	file: string;
	source: string;
	output: string;
	/** Standard input, for programs that read it. */
	input?: string;
}

export const examples: Example[] = [
	{
		slug: 'fizzbuzz',
		title: 'FizzBuzz',
		description: 'A function that picks a label for each number, and a loop over a range.',
		features: ['if as a value', 'range loop'],
		file: 'fizzbuzz.ct',
		source: fizzbuzzSource,
		output: fizzbuzzOutput,
	},
	{
		slug: 'fibonacci',
		title: 'Fibonacci',
		description: 'Fibonacci numbers, computed by recursion and by a loop that keeps the last two values.',
		features: ['recursion', 'mutable locals', 'integer types'],
		file: 'fibonacci.ct',
		source: fibonacciSource,
		output: fibonacciOutput,
	},
	{
		slug: 'shapes',
		title: 'Shapes',
		description: 'Two shapes that implement one interface, a generic function, and a list that holds both.',
		features: ['interfaces', 'generic functions', 'any'],
		file: 'shapes.ct',
		source: shapesSource,
		output: shapesOutput,
	},
	{
		slug: 'rpn-calculator',
		title: 'RPN calculator',
		description: 'A reverse Polish notation calculator whose errors are values, with messages and ? that passes them up.',
		features: ['enums', 'error enums', '?'],
		file: 'rpn-calculator.ct',
		source: rpnSource,
		output: rpnOutput,
	},
	{
		slug: 'linked-stack',
		title: 'A persistent stack',
		description: 'A generic stack in which each node holds the rest of the stack in a Heap, and push and pop consume the old stack.',
		features: ['generics', 'Heap', 'moves'],
		file: 'linked-stack.ct',
		source: stackSource,
		output: stackOutput,
	},
	{
		slug: 'binary-tree',
		title: 'Expression tree',
		description: 'An expression tree of boxed nodes, evaluated and printed by recursion.',
		features: ['recursive enums', 'Heap', 'match'],
		file: 'binary-tree.ct',
		source: treeSource,
		output: treeOutput,
	},
	{
		slug: 'bank-errors',
		title: 'Bank ledger with errors',
		description: 'A small ledger whose operations return Result, with an error enum, ? across several functions, and main returning Result.',
		features: ['Result', 'from', 'main returning Result'],
		file: 'bank-errors.ct',
		source: bankSource,
		output: bankOutput,
	},
	{
		slug: 'word-count',
		title: 'Word count',
		description: 'Count the words in the standard input and print them in sorted order, with a map and a line-reading loop.',
		features: ['standard input', 'Map', 'sorting'],
		file: 'word-count.ct',
		source: wordSource,
		output: wordOutput,
		input: wordInput,
	},
	{
		slug: 'tasks-and-channels',
		title: 'Tasks and channels',
		description: 'Four tasks each sum a quarter of a range and send the result through a channel.',
		features: ['task.spawn', 'Channel', 'join'],
		file: 'tasks-and-channels.ct',
		source: tasksSource,
		output: tasksOutput,
	},
	{
		slug: 'select-and-threads',
		title: 'Selecting across channels',
		description: 'Wait on multiple channels at once with select, cloning channel handles for each spawned task.',
		features: ['select', 'Channel', 'task.spawn'],
		file: 'select-and-threads.ct',
		source: selectSource,
		output: selectOutput,
	},
	{
		slug: 'json-config',
		title: 'JSON configuration',
		description: 'Parse a JSON document into a typed struct with the official json package, update fields, and serialize it back.',
		features: ['use json', 'Serialize', 'Deserialize'],
		file: 'json-config.ct',
		source: jsonConfigSource,
		output: jsonConfigOutput,
	},
	{
		slug: 'c-interop',
		title: 'Calling C with extern "C"',
		description: 'Declare C standard library functions with extern "C", pass a CString, and call them inside unsafe.',
		features: ['extern "C"', 'CString', 'unsafe'],
		file: 'c-interop.ct',
		source: cInteropSource,
		output: cInteropOutput,
	},
	{
		slug: 'cli-args',
		title: 'Command-line arguments',
		description: 'Define typed flags, options, and positional arguments with the official args package.',
		features: ['use args', 'Args', 'Deserialize'],
		file: 'cli-args.ct',
		source: cliArgsSource,
		output: cliArgsOutput,
	},
	{
		slug: 'scoped-threads',
		title: 'Scoped OS threads',
		description: 'Borrow local mutable variables across operating-system threads safely using thread.scope.',
		features: ['thread.scope', 'borrows', 'OS threads'],
		file: 'scoped-threads.ct',
		source: scopedThreadsSource,
		output: scopedThreadsOutput,
	},
];

export function bySlug(slug: string): Example {
	const found = examples.find((e) => e.slug === slug);
	if (!found) throw new Error(`unknown example: ${slug}`);
	return found;
}

/** The command that runs an example, as the reader would type it. */
export function commandFor(example: Example): string {
	return example.input === undefined
		? `carrot run ${example.file}`
		: `carrot run ${example.file} < ${example.file.replace('.ct', '.in')}`;
}
