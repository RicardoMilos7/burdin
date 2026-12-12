/** @param {Record<string, string>} c */
function tokens(c) {
	return [
		{ scope: ['comment', 'punctuation.definition.comment'], settings: { foreground: c.comment } },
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
			scope: ['entity.name.type', 'support.type', 'entity.name.function', 'entity.name'],
			settings: { foreground: c.strong },
		},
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
		comment: '#d8bfc1',
		keyword: '#ffb478',
		punct: '#d9bfcb',
		string: '#9fe3ca',
		number: '#e5c4ff',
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
		comment: '#70505b',
		keyword: '#913306',
		punct: '#70505b',
		string: '#185b49',
		number: '#694382',
		self: '#563843',
	}),
};
