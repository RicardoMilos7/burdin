/** @param {Record<string, string>} c */
function tokens(c) {
	return [
		{ scope: ['comment', 'punctuation.definition.comment'], settings: { foreground: c.comment, fontStyle: 'italic' } },
		{
			scope: ['keyword', 'storage', 'storage.type', 'storage.modifier', 'keyword.control', 'keyword.declaration'],
			settings: { foreground: c.keyword },
		},
		{ scope: ['keyword.operator', 'punctuation'], settings: { foreground: c.punct } },
		{ scope: ['string', 'string.quoted', 'constant.character.escape'], settings: { foreground: c.string } },
		{
			scope: ['meta.interpolation', 'punctuation.section.interpolation'],
			settings: { foreground: c.text },
		},
		{ scope: ['punctuation.section.interpolation.begin', 'punctuation.section.interpolation.end'], settings: { foreground: c.keyword } },
		{ scope: ['constant.numeric', 'constant.language', 'constant.character'], settings: { foreground: c.number } },
		{
			scope: ['entity.name.type', 'support.type', 'entity.other.inherited-class'],
			settings: { foreground: c.type },
		},
		{
			scope: ['entity.name.function', 'support.function', 'meta.function-call entity.name.function'],
			settings: { foreground: c.fn },
		},
		{
			scope: ['support.type.property-name', 'entity.name.tag', 'entity.other.attribute-name', 'variable.other.property'],
			settings: { foreground: c.property },
		},
		{ scope: ['entity.name'], settings: { foreground: c.strong } },
		{ scope: ['variable.language.self', 'variable.language'], settings: { foreground: c.self } },
		{ scope: ['invalid'], settings: { foreground: c.keyword, fontStyle: 'underline' } },
	];
}

export const ironDark = {
	name: 'carrot-iron-dark',
	type: 'dark',
	colors: { 'editor.background': '#332630', 'editor.foreground': '#ffe9dc' },
	tokenColors: tokens({
		text: '#ffe9dc',
		strong: '#fff7ef',
		comment: '#c9b0b8',
		keyword: '#ffb478',
		type: '#8fd4ff',
		fn: '#f7b2e8',
		property: '#ffd09b',
		punct: '#d9bfcb',
		string: '#9fe3ca',
		number: '#d9b8ff',
		self: '#f2dcd4',
	}),
};

export const ironLight = {
	name: 'carrot-iron-light',
	type: 'light',
	colors: { 'editor.background': '#ffebd8', 'editor.foreground': '#432934' },
	tokenColors: tokens({
		text: '#432934',
		strong: '#34212e',
		comment: '#6b4d58',
		keyword: '#913306',
		type: '#175676',
		fn: '#7a2e6d',
		property: '#824115',
		punct: '#70505b',
		string: '#185b49',
		number: '#694382',
		self: '#563843',
	}),
};
