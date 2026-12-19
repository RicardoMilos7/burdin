// Each open source panel owns its feedback and pending clipboard request.
export function installExampleCopy(panel: HTMLElement) {
	const copy = panel.querySelector<HTMLButtonElement>('[data-example-copy]');
	const status = panel.querySelector<HTMLElement>('[data-copy-status]');
	const pre = panel.querySelector('pre');
	const code = pre?.querySelector('code');
	if (!copy || !status || !pre || !code) return;

	let attempt = 0;
	let reset: ReturnType<typeof setTimeout> | undefined;
	const clear = () => {
		attempt++;
		clearTimeout(reset);
		copy.textContent = 'Copy';
		status.textContent = '';
	};
	copy.addEventListener('click', async () => {
		clear();
		const current = attempt;
		try {
			await navigator.clipboard.writeText(code.textContent ?? '');
			if (current !== attempt || panel.hidden) return;
			copy.textContent = 'Copied';
			status.textContent = 'Code copied to clipboard.';
		} catch {
			if (current !== attempt || panel.hidden) return;
			pre.focus();
			const selection = panel.ownerDocument.getSelection();
			if (selection) {
				const range = panel.ownerDocument.createRange();
				range.selectNodeContents(code);
				selection.removeAllRanges();
				selection.addRange(range);
			}
			copy.textContent = 'Copy manually';
			status.textContent = selection
				? 'Clipboard unavailable. Code selected. Press Ctrl+C or Command+C to copy.'
				: 'Clipboard unavailable. Select the code and use your usual copy command.';
		}
		// Keep the explanation available until a retry or the panel closes.
		reset = setTimeout(() => { copy.textContent = 'Copy'; }, 1400);
	});
	return clear;
}
