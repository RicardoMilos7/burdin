const root = document.documentElement;
const stages = document.querySelectorAll<HTMLElement>('[data-desktop-ui]');
const buttons = document.querySelectorAll<HTMLButtonElement>('[data-radish-theme]');
const savedTheme = (): string | null => {
    try {
        return localStorage.getItem('carrot-theme');
    } catch {
        return null;
    }
};
const systemTheme = (): 'dark' | 'light' =>
    matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';

function applyTheme(theme: 'dark' | 'light', save = false) {
    const night = theme === 'dark';
    root.dataset.theme = theme;
    for (const stage of stages) stage.dataset.style = night ? 'night' : 'day';
    for (const button of buttons) button.setAttribute('aria-pressed', String(night));
    if (save) {
        try {
            localStorage.setItem('carrot-theme', theme);
        } catch {
            /* Optional. */
        }
    }
}

const initial = root.dataset.theme;
const start: 'dark' | 'light' =
    initial === 'dark' || initial === 'light'
        ? initial
        : savedTheme() === 'dark' || savedTheme() === 'light'
          ? (savedTheme() as 'dark' | 'light')
          : systemTheme();
applyTheme(start);

for (const button of buttons) {
    button.addEventListener('click', () => {
        applyTheme(root.dataset.theme === 'dark' ? 'light' : 'dark', true);
    });
}

window.addEventListener('storage', (event) => {
    if (event.key !== 'carrot-theme') return;
    applyTheme(event.newValue === 'dark' || event.newValue === 'light' ? event.newValue : systemTheme());
});

const media = matchMedia('(prefers-color-scheme: dark)');
media.addEventListener('change', () => {
    if (savedTheme() === null) applyTheme(systemTheme());
});
