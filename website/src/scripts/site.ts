const root = document.documentElement;
const theme = document.querySelector<HTMLButtonElement>('#theme')!;
theme.ariaPressed = String(root.dataset.theme === 'dark');
theme.onclick = () => {
	const next = root.dataset.theme === 'dark' ? 'light' : 'dark';
	root.dataset.theme = next;
	theme.ariaPressed = String(next === 'dark');
	try {
		localStorage.setItem('carrot-theme', next);
	} catch {}
};

const dialog = document.querySelector('dialog')!;
const input = dialog.querySelector('input')!;
const results = dialog.querySelector('#results')!;
const status = dialog.querySelector('p')!;
document.querySelector<HTMLButtonElement>('#search')!.onclick = () => dialog.showModal();
document.addEventListener('keydown', (event) => {
	if (!dialog.open && (event.key === '/' || ((event.metaKey || event.ctrlKey) && event.key === 'k'))) {
		event.preventDefault();
		dialog.showModal();
	}
});
let revision = 0;
input.oninput = async () => {
	const query = input.value.trim();
	const current = ++revision;
	results.replaceChildren();
	status.textContent = query ? 'Searching…' : '';
	if (!query) return;
	if (import.meta.env.DEV) {
		const matches = Array.from(dialog.querySelectorAll('#dev-index a')).filter((link) =>
			link.textContent?.toLowerCase().includes(query.toLowerCase()),
		);
		status.textContent = matches.length + ' matching titles or descriptions';
		results.append(...matches.map((link) => link.cloneNode(true)));
		return;
	}
	try {
		const engine = await import(/* @vite-ignore */ dialog.dataset.index!);
		const { results: hits } = await engine.search(query);
		const items = await Promise.all(hits.slice(0, 20).map((hit) => hit.data()));
		if (current !== revision) return;
		status.textContent = hits.length
			? `Showing ${items.length} of ${hits.length} results`
			: 'No matches. Try a shorter phrase.';
		for (const item of items) {
			const link = document.createElement('a');
			link.href = item.url;
			link.textContent = item.meta.title;
			const excerpt = document.createElement('small');
			excerpt.textContent = item.excerpt.replace(/<\/?mark>/g, '');
			link.append(excerpt);
			results.append(link);
		}
	} catch {
		if (current === revision) status.textContent = 'Search index unavailable. Browse the chapters instead.';
	}
};

const browse = document.querySelector<HTMLButtonElement>('#browse');
if (browse) {
	browse.hidden = false;
	browse.onclick = () => {
		const expanded = browse.getAttribute('aria-expanded') === 'true';
		browse.setAttribute('aria-expanded', String(!expanded));
	};
}

if (navigator.clipboard) {
	for (const pre of document.querySelectorAll('article pre.astro-code')) {
		const wrap = document.createElement('div');
		wrap.className = 'copyable';
		const button = document.createElement('button');
		button.textContent = 'Copy';
		button.setAttribute('aria-live', 'polite');
		button.onclick = async () => {
			try {
				await navigator.clipboard.writeText(pre.textContent ?? '');
				button.textContent = 'Copied';
			} catch {
				button.textContent = 'Select text to copy';
			}
			setTimeout(() => (button.textContent = 'Copy'), 2000);
		};
		pre.replaceWith(wrap);
		wrap.append(pre, button);
	}
}
