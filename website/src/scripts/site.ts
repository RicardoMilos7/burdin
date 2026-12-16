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

const detectedOs = (() => {
	const ua = (navigator.userAgent || '').toLowerCase();
	const userAgentData = (navigator as Navigator & { userAgentData?: { platform?: string } }).userAgentData;
	const platform = (userAgentData?.platform || navigator.platform || '').toLowerCase();
	if (ua.includes('windows') || platform.includes('win')) return 'windows';
	if (ua.includes('mac os') || ua.includes('macintosh') || platform.includes('mac')) return 'macos';
	if (ua.includes('linux') || ua.includes('x11') || platform.includes('linux')) return 'linux';
	return null;
})();
if (detectedOs) {
	for (const details of document.querySelectorAll<HTMLDetailsElement>('details[name="platform"][data-os]')) {
		if (details.dataset.os === detectedOs) {
			details.open = true;
			details.classList.add('detected');
		}
	}
}

if (navigator.clipboard) {
	const clipboardIcon =
		'<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="8" y="2" width="8" height="4" rx="1"/><path d="M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2"/></svg>';
	const checkIcon =
		'<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M20 6 9 17l-5-5"/></svg>';
	for (const pre of document.querySelectorAll('article pre.astro-code')) {
		const wrap = document.createElement('div');
		wrap.className = 'copyable';
		const button = document.createElement('button');
		button.innerHTML = clipboardIcon;
		button.setAttribute('aria-label', 'Copy code');
		button.title = 'Copy';
		button.onclick = async () => {
			try {
				await navigator.clipboard.writeText(pre.textContent ?? '');
				button.innerHTML = checkIcon;
				button.setAttribute('aria-label', 'Copied');
				button.title = 'Copied';
			} catch {
				button.title = 'Select text to copy';
			}
			setTimeout(() => {
				button.innerHTML = clipboardIcon;
				button.setAttribute('aria-label', 'Copy code');
				button.title = 'Copy';
			}, 2000);
		};
		pre.replaceWith(wrap);
		wrap.append(pre, button);
	}
}
