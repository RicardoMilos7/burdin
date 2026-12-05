// The search box and UI controls of `burdin doc` (spec/doc.md, DC18). The index is `search-index.js`, a script that
// sets `window.BURDIN_DOC_INDEX`, so the site works when opened from disk. Everything runs in the browser.
(function () {
    "use strict";
    var index = window.BURDIN_DOC_INDEX || [];
    var root = window.BURDIN_DOC_ROOT || "";
    var input = document.getElementById("search");
    var drawer = document.getElementById("search-drawer");
    var results = document.getElementById("search-results");
    var content = document.getElementById("content");
    var searchToggle = document.getElementById("search-toggle");
    var settingsToggle = document.getElementById("settings-toggle");
    var settingsPopover = document.getElementById("settings-popover");
    var helpToggle = document.getElementById("help-toggle");
    var helpPopover = document.getElementById("help-popover");

    var KIND_CLASS = {
        "module": "item-kind-module",
        "struct": "item-kind-struct",
        "enum": "item-kind-enum",
        "error enum": "item-kind-error",
        "interface": "item-kind-interface",
        "function": "item-kind-fn",
        "extern function": "item-kind-extern",
        "type alias": "item-kind-type",
        "constant": "item-kind-const",
        "annotation": "item-kind-annotation",
        "method": "item-kind-fn",
        "required method": "item-kind-fn",
        "provided method": "item-kind-fn",
        "extension method": "item-kind-fn",
        "operator": "item-kind-interface"
    };

    function closePopovers() {
        if (settingsPopover) {
            settingsPopover.hidden = true;
        }
        if (settingsToggle) {
            settingsToggle.setAttribute("aria-expanded", "false");
        }
        if (helpPopover) {
            helpPopover.hidden = true;
        }
        if (helpToggle) {
            helpToggle.setAttribute("aria-expanded", "false");
        }
    }

    function openSearch() {
        closePopovers();
        if (drawer) {
            drawer.hidden = false;
        }
        if (input) {
            input.focus();
            input.select();
        }
    }

    function closeSearch() {
        if (input) {
            input.value = "";
            input.blur();
        }
        if (drawer) {
            drawer.hidden = true;
        }
        if (results) {
            results.hidden = true;
        }
        if (content) {
            content.hidden = false;
        }
    }

    // Lower is better: an exact name, a name that starts with the query, a name that contains it, a path that
    // contains it. Anything else does not match.
    function score(entry, query) {
        var name = entry.n.toLowerCase();
        var path = entry.p.toLowerCase();
        if (name === query) {
            return 0;
        }
        if (name.indexOf(query) === 0) {
            return 1;
        }
        if (name.indexOf(query) !== -1) {
            return 2;
        }
        if (path.indexOf(query) !== -1) {
            return 3;
        }
        return -1;
    }

    function search(query) {
        var found = [];
        for (var i = 0; i < index.length; i++) {
            var s = score(index[i], query);
            if (s >= 0) {
                found.push({ entry: index[i], score: s });
            }
        }
        found.sort(function (a, b) {
            if (a.score !== b.score) {
                return a.score - b.score;
            }
            return a.entry.p < b.entry.p ? -1 : a.entry.p > b.entry.p ? 1 : 0;
        });
        return found.slice(0, 50);
    }

    function show(found, query) {
        results.textContent = "";
        var header = document.createElement("p");
        header.className = "search-header";
        header.textContent = found.length === 0
            ? "No results for \u201c" + query + "\u201d."
            : found.length + (found.length === 1 ? " result" : " results") + " for \u201c" + query + "\u201d";
        results.appendChild(header);
        found.forEach(function (f) {
            var a = document.createElement("a");
            a.className = "result";
            a.href = root + f.entry.u;
            var kind = document.createElement("span");
            kind.className = "result-kind";
            kind.textContent = f.entry.k;
            var strong = document.createElement("strong");
            if (KIND_CLASS[f.entry.k]) {
                strong.className = KIND_CLASS[f.entry.k];
            }
            strong.textContent = f.entry.p;
            a.appendChild(kind);
            a.appendChild(strong);
            if (f.entry.d) {
                var desc = document.createElement("small");
                desc.textContent = f.entry.d;
                a.appendChild(desc);
            }
            results.appendChild(a);
        });
    }

    function update() {
        if (!input || !results || !content) {
            return;
        }
        var query = input.value.trim().toLowerCase();
        if (query === "") {
            results.hidden = true;
            content.hidden = false;
            return;
        }
        show(search(query), input.value.trim());
        results.hidden = false;
        content.hidden = true;
    }

    if (searchToggle) {
        searchToggle.addEventListener("click", function () {
            if (drawer && !drawer.hidden && (!input || input.value.trim() === "")) {
                closeSearch();
            } else {
                openSearch();
            }
        });
    }

    if (input && results && content) {
        input.addEventListener("input", update);
        input.addEventListener("keydown", function (event) {
            if (event.key === "Escape") {
                closeSearch();
            } else if (event.key === "Enter") {
                var first = results.querySelector("a.result");
                if (first) {
                    window.location.href = first.href;
                }
            }
        });
    }

    // Settings popover & theme switcher
    var themeChoices = document.querySelectorAll("[data-set-theme]");
    function applyTheme(theme) {
        if (theme === "light" || theme === "dark") {
            document.documentElement.setAttribute("data-theme", theme);
        } else {
            document.documentElement.removeAttribute("data-theme");
        }
        var active = theme === "light" || theme === "dark" ? theme : "system";
        for (var i = 0; i < themeChoices.length; i++) {
            themeChoices[i].classList.toggle("active", themeChoices[i].getAttribute("data-set-theme") === active);
        }
    }
    var savedTheme = null;
    try {
        savedTheme = localStorage.getItem("burdin-doc-theme");
    } catch (e) {
        savedTheme = null;
    }
    applyTheme(savedTheme);
    for (var ti = 0; ti < themeChoices.length; ti++) {
        themeChoices[ti].addEventListener("click", function (event) {
            var chosen = event.currentTarget.getAttribute("data-set-theme");
            try {
                if (chosen === "light" || chosen === "dark") {
                    localStorage.setItem("burdin-doc-theme", chosen);
                } else {
                    localStorage.removeItem("burdin-doc-theme");
                }
            } catch (e) {
                // Ignore storage errors under restricted file:// contexts.
            }
            applyTheme(chosen === "system" ? null : chosen);
        });
    }

    if (settingsToggle && settingsPopover) {
        settingsToggle.addEventListener("click", function (event) {
            event.stopPropagation();
            var wasOpen = !settingsPopover.hidden;
            closePopovers();
            settingsPopover.hidden = wasOpen;
            settingsToggle.setAttribute("aria-expanded", wasOpen ? "false" : "true");
        });
    }

    if (helpToggle && helpPopover) {
        helpToggle.addEventListener("click", function (event) {
            event.stopPropagation();
            var wasOpen = !helpPopover.hidden;
            closePopovers();
            helpPopover.hidden = wasOpen;
            helpToggle.setAttribute("aria-expanded", wasOpen ? "false" : "true");
        });
    }

    document.addEventListener("click", function (event) {
        if (settingsPopover && !settingsPopover.hidden && !settingsPopover.contains(event.target)) {
            closePopovers();
        }
        if (helpPopover && !helpPopover.hidden && !helpPopover.contains(event.target)) {
            closePopovers();
        }
    });

    // Keyboard shortcuts
    document.addEventListener("keydown", function (event) {
        if (event.ctrlKey || event.metaKey || event.altKey) {
            return;
        }
        if (event.key === "Escape") {
            closePopovers();
            if (drawer && !drawer.hidden) {
                closeSearch();
            }
            return;
        }
        var active = document.activeElement;
        if (active && (active.tagName === "INPUT" || active.tagName === "TEXTAREA" || active.isContentEditable)) {
            return;
        }
        if (event.key === "/" || event.key === "s" || event.key === "S") {
            event.preventDefault();
            openSearch();
        } else if (event.key === "?" && helpPopover && helpToggle) {
            event.preventDefault();
            var wasOpen = !helpPopover.hidden;
            closePopovers();
            helpPopover.hidden = wasOpen;
            helpToggle.setAttribute("aria-expanded", wasOpen ? "false" : "true");
        }
    });

    // Global collapse / expand all <details> ("Summary" button)
    var toggleAllBtn = document.getElementById("toggle-all");
    if (toggleAllBtn) {
        var details = document.querySelectorAll("main details");
        if (details.length === 0) {
            toggleAllBtn.hidden = true;
        } else {
            var labelSpan = toggleAllBtn.querySelector("span");
            var syncLabel = function () {
                var anyOpen = false;
                for (var i = 0; i < details.length; i++) {
                    if (details[i].open) {
                        anyOpen = true;
                        break;
                    }
                }
                if (labelSpan) {
                    labelSpan.textContent = anyOpen ? "Summary" : "Show all";
                }
            };
            syncLabel();
            toggleAllBtn.addEventListener("click", function () {
                var anyOpen = false;
                for (var i = 0; i < details.length; i++) {
                    if (details[i].open) {
                        anyOpen = true;
                        break;
                    }
                }
                for (var j = 0; j < details.length; j++) {
                    details[j].open = !anyOpen;
                }
                syncLabel();
            });
        }
    }

    // Copy item/module path button
    var copyBtns = document.querySelectorAll(".copy-path");
    for (var ci = 0; ci < copyBtns.length; ci++) {
        copyBtns[ci].addEventListener("click", function (event) {
            var btn = event.currentTarget;
            var path = btn.getAttribute("data-path") || "";
            if (navigator.clipboard && navigator.clipboard.writeText) {
                navigator.clipboard.writeText(path).catch(function () {});
            }
            btn.title = "Copied: " + path;
            setTimeout(function () {
                btn.title = "Copy item path to clipboard";
            }, 1500);
        });
    }

    // Mobile sidebar toggle
    var sidebarToggle = document.getElementById("sidebar-toggle");
    var sidebar = document.getElementById("sidebar");
    if (sidebarToggle && sidebar) {
        sidebarToggle.addEventListener("click", function () {
            var open = sidebar.classList.toggle("open");
            sidebarToggle.setAttribute("aria-expanded", open ? "true" : "false");
        });
    }
})();
