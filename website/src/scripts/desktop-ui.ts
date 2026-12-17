for (const stage of document.querySelectorAll<HTMLElement>('[data-desktop-ui]')) {
    const theme = stage.querySelector<HTMLButtonElement>('[data-ui-theme]');
    const label = stage.querySelector<HTMLElement>('[data-ui-theme-label]');

    function setTheme(night: boolean, save = false) {
        stage.dataset.style = night ? 'night' : 'day';
        document.documentElement.dataset.theme = night ? 'dark' : 'light';
        stage.closest('main')?.toggleAttribute('data-ui-night', night);
        theme?.setAttribute('aria-pressed', String(night));
        if (label) label.textContent = night ? 'Switch to Day' : 'Switch to Night';
        if (save) {
            try { localStorage.setItem('carrot-desktop-ui', night ? 'night' : 'day'); } catch { /* Optional. */ }
        }
    }

    try { setTheme(localStorage.getItem('carrot-desktop-ui') === 'night'); } catch { setTheme(false); }
    theme?.removeAttribute('disabled');
    theme?.addEventListener('click', () => setTheme(stage.dataset.style !== 'night', true));
}
