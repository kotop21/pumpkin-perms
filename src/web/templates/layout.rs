use std::fmt::Write;

/// All built-in DaisyUI v5 themes available in the top-right theme switcher.
pub const DAISY_THEMES: &[&str] = &[
    "light",
    "dark",
    "cupcake",
    "bumblebee",
    "emerald",
    "corporate",
    "synthwave",
    "retro",
    "cyberpunk",
    "valentine",
    "halloween",
    "garden",
    "forest",
    "aqua",
    "lofi",
    "pastel",
    "fantasy",
    "wireframe",
    "black",
    "luxury",
    "dracula",
    "cmyk",
    "autumn",
    "business",
    "acid",
    "lemonade",
    "night",
    "coffee",
    "winter",
    "dim",
    "nord",
    "sunset",
    "caramellatte",
    "abyss",
    "silk",
];

#[derive(Debug, Clone)]
pub struct Toast {
    pub alert_class: &'static str,
    pub message: String,
}

impl Toast {
    pub fn success(message: &str) -> Self {
        Self {
            alert_class: "alert-success",
            message: message.to_string(),
        }
    }

    pub fn info(message: &str) -> Self {
        Self {
            alert_class: "alert-info",
            message: message.to_string(),
        }
    }

    pub fn error(message: &str) -> Self {
        Self {
            alert_class: "alert-error",
            message: message.to_string(),
        }
    }
}

/// Escapes special HTML characters to prevent XSS in server-rendered fragments.
pub fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Percent-encodes path segments safely for HTMX target URLs.
pub fn encode_segment(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.') {
            out.push(char::from(*b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// Renders the header Save + Reset action group (visible only when `dirty` is true).
pub fn render_save_button(dirty: bool, oob: bool) -> String {
    let hidden_cls = if dirty { "" } else { " hidden" };
    let oob_attr = if oob { r##" hx-swap-oob="outerHTML""## } else { "" };
    format!(
        r##"<div id="save-actions" class="flex items-center gap-1.5{hidden_cls}"{oob_attr}>
  <button id="save-changes-btn" type="button" class="btn btn-success btn-xs gap-1" data-dirty="{dirty}" hx-post="/save" hx-target="#save-actions" hx-swap="outerHTML">
    <svg xmlns="http://www.w3.org/2000/svg" class="h-3.5 w-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2"><path stroke-linecap="round" stroke-linejoin="round" d="M5 13l4 4L19 7" /></svg>
    <span>Save</span>
  </button>
  <button id="discard-changes-btn" type="button" class="btn btn-outline btn-neutral btn-xs gap-1" hx-post="/discard" hx-target="#editor-panel" hx-swap="innerHTML" hx-confirm="Discard all unsaved changes and reload from disk?">
    <svg xmlns="http://www.w3.org/2000/svg" class="h-3.5 w-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2"><path stroke-linecap="round" stroke-linejoin="round" d="M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15" /></svg>
    <span>Reset</span>
  </button>
</div>"##
    )
}

/// Renders the outer HTML shell with DaisyUI v5 (all themes), Tailwind v4 browser, and HTMX 2.
pub fn render_shell(sidebar_html: &str, main_html: &str, modals_html: &str, dirty: bool) -> String {
    let theme_items = render_theme_dropdown_items();
    let save_btn = render_save_button(dirty, false);
    format!(
        r##"<!DOCTYPE html>
<html lang="en" data-theme="dark">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>Pumpkin Perms</title>
  <link href="https://cdn.jsdelivr.net/npm/daisyui@5" rel="stylesheet" type="text/css" />
  <link href="https://cdn.jsdelivr.net/npm/daisyui@5/themes.css" rel="stylesheet" type="text/css" />
  <script src="https://cdn.jsdelivr.net/npm/@tailwindcss/browser@4"></script>
  <script src="https://unpkg.com/htmx.org@2.0.4"></script>
  <style>
    @media (min-width: 64rem) {{
      html[data-sidebar="collapsed"] #app-drawer {{ grid-template-columns: minmax(0, 1fr) !important; }}
      html[data-sidebar="collapsed"] #app-drawer > .drawer-content {{ grid-column-start: 1 !important; width: 100% !important; }}
      html[data-sidebar="collapsed"] #sidebar-aside {{ display: none !important; }}
    }}
  </style>
  <script>
    (function() {{
      try {{
        const savedTheme = localStorage.getItem('pumpkin_daisy_theme') || 'dark';
        document.documentElement.setAttribute('data-theme', savedTheme);
        if (localStorage.getItem('pumpkin_sidebar_collapsed') === 'true') {{
          document.documentElement.setAttribute('data-sidebar', 'collapsed');
        }}
      }} catch (_) {{}}
    }})();
  </script>
</head>
<body class="min-h-screen bg-base-200 text-base-content">
  <div id="app-drawer" class="drawer lg:drawer-open">
    <input id="main-drawer" type="checkbox" class="drawer-toggle" />
    <div class="drawer-content flex flex-col min-h-screen">
      <header class="navbar bg-base-100 border-b border-base-300 sticky top-0 z-30 px-4">
        <div class="flex-none flex items-center gap-1 mr-1">
          <label for="main-drawer" class="btn btn-square btn-ghost btn-sm lg:hidden" aria-label="Toggle menu">
            <svg xmlns="http://www.w3.org/2000/svg" fill="none" viewBox="0 0 24 24" class="inline-block h-5 w-5 stroke-current"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 6h16M4 12h16M4 18h16"></path></svg>
          </label>
          <button
            id="sidebar-toggle-btn"
            type="button"
            class="btn btn-square btn-ghost btn-sm hidden lg:inline-flex"
            title="Collapse / expand sidebar"
            aria-label="Toggle sidebar"
            onclick="ppToggleSidebar()">
            <svg xmlns="http://www.w3.org/2000/svg" class="h-5 w-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2"><path stroke-linecap="round" stroke-linejoin="round" d="M4 6h16M4 12h10M4 18h16" /><rect x="3" y="4" width="18" height="16" rx="2" stroke-width="1.8" fill="none" opacity="0.35" /></svg>
          </button>
        </div>
        <div class="flex-1 flex items-center gap-2.5">
          <a href="/" class="badge badge-soft badge-primary badge-lg font-bold tracking-tight px-3 py-3">
            Pumpkin Perms
          </a>
          {save_btn}
        </div>
        <div class="flex-none flex items-center gap-2">
          <button
            class="btn btn-ghost btn-sm"
            hx-get="/partials/audit"
            hx-target="#editor-panel"
            hx-swap="innerHTML">
            Audit Log
          </button>
          <div class="dropdown dropdown-end">
            <div tabindex="0" role="button" class="btn btn-sm btn-outline gap-2">
              <svg xmlns="http://www.w3.org/2000/svg" class="h-4 w-4" fill="none" viewBox="0 0 24 24" stroke="currentColor"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M7 21a4 4 0 01-4-4V5a2 2 0 012-2h4a2 2 0 012 2v12a4 4 0 01-4 4zm0 0h12a2 2 0 002-2v-4a2 2 0 00-2-2h-2.343M11 7.343l1.657-1.657a2 2 0 012.828 0l2.829 2.829a2 2 0 010 2.828l-8.486 8.485M7 17h.01" /></svg>
              <span>Theme</span>
              <svg width="12px" height="12px" class="inline-block h-2 w-2 fill-current opacity-60" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 2048 2048"><path d="M1799 349l242 241-1017 1017L7 590l242-241 775 775 775-775z"></path></svg>
            </div>
            <ul tabindex="0" class="dropdown-content bg-base-100 rounded-box z-50 w-56 max-h-96 overflow-y-auto p-2 shadow-2xl border border-base-300 mt-2">
              {theme_items}
            </ul>
          </div>
        </div>
      </header>

      <main id="editor-panel" class="flex-1 flex flex-col w-full">
        {main_html}
      </main>
    </div>

    <aside id="sidebar-aside" class="drawer-side z-40">
      <label for="main-drawer" aria-label="close sidebar" class="drawer-overlay"></label>
      <div id="sidebar-container" class="w-80 min-h-full bg-base-100 border-r border-base-300 flex flex-col">
        {sidebar_html}
      </div>
    </aside>
  </div>

  <div id="toast-region" class="toast toast-end toast-top top-16 z-50"></div>
  {modals_html}

  <script>
    window.ppSyncThemeUi = function() {{
      let active = 'dark';
      try {{
        active = localStorage.getItem('pumpkin_daisy_theme') || document.documentElement.getAttribute('data-theme') || 'dark';
      }} catch (_) {{}}
      document.documentElement.setAttribute('data-theme', active);
      const radio = document.querySelector('.theme-controller[value="' + active + '"]');
      if (radio) radio.checked = true;
    }};

    window.ppSyncSidebarUi = function() {{
      let collapsed = false;
      try {{
        collapsed = localStorage.getItem('pumpkin_sidebar_collapsed') === 'true';
      }} catch (_) {{}}
      if (collapsed) {{
        document.documentElement.setAttribute('data-sidebar', 'collapsed');
      }} else {{
        document.documentElement.removeAttribute('data-sidebar');
      }}
      const drawer = document.getElementById('app-drawer');
      if (drawer) {{
        drawer.classList.toggle('lg:drawer-open', !collapsed);
      }}
    }};

    window.ppToggleSidebar = function() {{
      const root = document.documentElement;
      const collapsed = root.getAttribute('data-sidebar') !== 'collapsed';
      try {{
        localStorage.setItem('pumpkin_sidebar_collapsed', collapsed ? 'true' : 'false');
      }} catch (_) {{}}
      window.ppSyncSidebarUi();
    }};

    document.addEventListener('change', function(e) {{
      if (e.target && e.target.classList.contains('theme-controller')) {{
        const theme = e.target.value;
        document.documentElement.setAttribute('data-theme', theme);
        try {{
          localStorage.setItem('pumpkin_daisy_theme', theme);
        }} catch (_) {{}}
      }}
    }});
    window.ppPermSort = null;

    window.ppApplyPermSort = function() {{
      const sort = window.ppPermSort;
      document.querySelectorAll('.perm-sort-ind[data-sort-col]').forEach(el => {{
        const active = sort && el.dataset.sortCol === sort.col;
        el.textContent = active ? (sort.dir === 'asc' ? '▲' : '▼') : '⇅';
        el.classList.toggle('opacity-100', Boolean(active));
        el.classList.toggle('text-primary', Boolean(active));
        el.classList.toggle('opacity-40', !active);
      }});
      const tbody = document.getElementById('perm-nodes-tbody');
      if (!tbody) return;
      const rows = Array.from(tbody.querySelectorAll('tr[data-perm-row="1"]'));
      if (rows.length < 2) return;
      if (!sort) {{
        rows.sort((a, b) => Number(a.dataset.origIndex || 0) - Number(b.dataset.origIndex || 0));
        rows.forEach(r => tbody.appendChild(r));
        return;
      }}
      const factor = sort.dir === 'asc' ? 1 : -1;
      rows.sort((a, b) => {{
        let cmp = 0;
        if (sort.col === 'value') {{
          cmp = Number(a.dataset.sortValue || 0) - Number(b.dataset.sortValue || 0);
        }} else if (sort.col === 'expiry') {{
          cmp = Number(a.dataset.sortExpiry || 0) - Number(b.dataset.sortExpiry || 0);
        }} else if (sort.col === 'context') {{
          cmp = (a.dataset.sortContext || '').localeCompare(b.dataset.sortContext || '');
        }} else {{
          cmp = (a.dataset.sortNode || '').localeCompare(b.dataset.sortNode || '');
        }}
        if (cmp !== 0) return cmp * factor;
        return Number(a.dataset.origIndex || 0) - Number(b.dataset.origIndex || 0);
      }});
      rows.forEach(r => tbody.appendChild(r));
    }};

    window.ppSortPermTable = function(col) {{
      const cur = window.ppPermSort;
      const defaultDir = (col === 'value' || col === 'expiry') ? 'desc' : 'asc';
      if (!cur || cur.col !== col) {{
        window.ppPermSort = {{ col: col, dir: defaultDir }};
      }} else if (cur.dir === defaultDir) {{
        window.ppPermSort = {{ col: col, dir: defaultDir === 'asc' ? 'desc' : 'asc' }};
      }} else {{
        window.ppPermSort = null;
      }}
      window.ppApplyPermSort();
    }};

    window.ppSyncAllUi = function() {{
      try {{ localStorage.removeItem('pumpkin_perm_sort'); }} catch (_) {{}}
      window.ppSyncThemeUi();
      window.ppSyncSidebarUi();
      window.ppApplyPermSort();
    }};
    if (document.readyState === 'loading') {{
      document.addEventListener('DOMContentLoaded', window.ppSyncAllUi);
    }} else {{
      window.ppSyncAllUi();
    }}
    window.addEventListener('pageshow', window.ppSyncAllUi);
    document.addEventListener('htmx:afterSwap', window.ppApplyPermSort);
    window.addEventListener('beforeunload', function(e) {{
      const btn = document.getElementById('save-changes-btn');
      if (btn && btn.dataset.dirty === 'true') {{
        e.preventDefault();
        e.returnValue = '';
      }}
    }});

    window.ppDraggedGroup = null;
    window.ppDraggedInitialOrder = null;

    window.ppGroupOrder = function(container) {{
      if (!container) return [];
      return Array.from(container.querySelectorAll('.pp-group-chip[data-group-name]'))
        .map(el => el.dataset.groupName);
    }};

    window.ppGroupDragStart = function(e, el) {{
      const container = el.closest('#user-group-chips');
      window.ppDraggedGroup = el;
      window.ppDraggedInitialOrder = window.ppGroupOrder(container).join(',');
      el.classList.add('opacity-50');
      if (e.dataTransfer) {{
        e.dataTransfer.effectAllowed = 'move';
        e.dataTransfer.setData('text/plain', el.dataset.groupName || '');
      }}
    }};

    window.ppGroupDragOver = function(e, target) {{
      e.preventDefault();
      if (!window.ppDraggedGroup || window.ppDraggedGroup === target) return;
      const container = target.closest('#user-group-chips');
      if (!container) return;
      const items = Array.from(container.querySelectorAll('.pp-group-chip[data-group-name]'));
      const draggedIdx = items.indexOf(window.ppDraggedGroup);
      const targetIdx = items.indexOf(target);
      if (draggedIdx < 0 || targetIdx < 0) return;
      const rect = target.getBoundingClientRect();
      const threshold = draggedIdx > targetIdx ? rect.left + rect.width * 0.65 : rect.left + rect.width * 0.35;
      if (e.clientX < threshold) {{
        container.insertBefore(window.ppDraggedGroup, target);
      }} else {{
        container.insertBefore(window.ppDraggedGroup, target.nextSibling);
      }}
    }};

    window.ppGroupDrop = function(e) {{
      e.preventDefault();
    }};

    window.ppGroupDragEnd = function(e, el) {{
      el.classList.remove('opacity-50');
      const container = el.closest('#user-group-chips');
      const newOrder = window.ppGroupOrder(container).join(',');
      const initial = window.ppDraggedInitialOrder;
      const url = container ? container.dataset.reorderUrl : null;
      window.ppDraggedGroup = null;
      window.ppDraggedInitialOrder = null;
      if (url && newOrder && newOrder !== initial) {{
        htmx.ajax('POST', url, {{
          target: '#editor-panel',
          swap: 'innerHTML',
          values: {{ groups: newOrder }}
        }});
      }}
    }};

    window.ppPermSelected = function() {{
      const box = document.getElementById('perm-node-chips');
      if (!box) return [];
      return Array.from(box.querySelectorAll('[data-perm-chip]')).map(el => el.dataset.permChip);
    }};

    window.ppPermSync = function() {{
      const inp = document.getElementById('perm-node-input');
      const hidden = document.getElementById('perm-node-hidden');
      const list = document.getElementById('perm-node-suggestions');
      if (!inp || !hidden) return;
      const chips = window.ppPermSelected();
      const typed = inp.value.trim();
      hidden.value = typed ? chips.concat([typed]).join(',') : chips.join(',');
      if (!list) return;
      const lowerChips = chips.map(c => c.toLowerCase());
      list.querySelectorAll('li[data-perm-item]').forEach(li => {{
        const item = li.dataset.permItem;
        const exact = lowerChips.includes(item);
        const wildcard = !exact && lowerChips.some(c => c.endsWith('*') && item.startsWith(c.slice(0, -1)));
        const btn = li.querySelector('button');
        const check = li.querySelector('.perm-check');
        if (btn) {{
          btn.classList.toggle('bg-primary/20', exact);
          btn.classList.toggle('text-primary', exact || wildcard);
          btn.classList.toggle('font-semibold', exact);
          btn.classList.toggle('bg-primary/10', wildcard);
        }}
        if (check) {{
          check.classList.toggle('opacity-100', exact);
          check.classList.toggle('opacity-0', !exact);
        }}
      }});
    }};

    window.ppPermAdd = function(raw) {{
      const node = (raw || '').trim();
      const box = document.getElementById('perm-node-chips');
      if (!node || !box) return;
      const exists = window.ppPermSelected().some(c => c.toLowerCase() === node.toLowerCase());
      if (!exists) {{
        const chip = document.createElement('span');
        chip.dataset.permChip = node;
        chip.className = 'badge badge-primary badge-sm gap-1 font-mono shrink-0';
        const label = document.createElement('span');
        label.textContent = node;
        const rm = document.createElement('button');
        rm.type = 'button';
        rm.className = 'hover:text-error cursor-pointer leading-none font-sans';
        rm.textContent = '✕';
        rm.title = 'Remove';
        rm.onclick = function() {{ chip.remove(); window.ppPermSync(); }};
        chip.appendChild(label);
        chip.appendChild(rm);
        box.appendChild(chip);
      }}
      window.ppPermSync();
    }};

    window.ppPermToggle = function(raw) {{
      const node = (raw || '').trim();
      const box = document.getElementById('perm-node-chips');
      if (!node || !box) return;
      const existing = Array.from(box.querySelectorAll('[data-perm-chip]')).find(
        el => el.dataset.permChip.toLowerCase() === node.toLowerCase()
      );
      if (existing) {{
        existing.remove();
        window.ppPermSync();
      }} else {{
        window.ppPermAdd(node);
      }}
      const inp = document.getElementById('perm-node-input');
      if (inp) inp.focus();
    }};

    window.ppPermFilter = function(inp) {{
      const q = (inp.value || '').trim().toLowerCase();
      document.querySelectorAll('#perm-node-suggestions li[data-perm-item]').forEach(li => {{
        li.classList.toggle('hidden', Boolean(q) && !li.dataset.permItem.includes(q));
      }});
      window.ppPermSync();
    }};

    window.ppPermKey = function(e, inp) {{
      if (e.key === ' ' || e.key === 'Spacebar' || e.key === ',') {{
        const val = inp.value.trim();
        if (val) {{
          e.preventDefault();
          window.ppPermAdd(val);
          inp.value = '';
          window.ppPermFilter(inp);
        }}
      }} else if (e.key === 'Backspace' && inp.value === '') {{
        const box = document.getElementById('perm-node-chips');
        const last = box ? box.querySelector('[data-perm-chip]:last-child') : null;
        if (last) {{
          last.remove();
          window.ppPermSync();
        }}
      }}
    }};

    window.ppPermBeforeSubmit = function(e) {{
      window.ppPermSync();
      const hidden = document.getElementById('perm-node-hidden');
      const inp = document.getElementById('perm-node-input');
      if (!hidden || !hidden.value.trim()) {{
        e.preventDefault();
        if (inp) inp.focus();
      }}
    }};
  </script>
</body>
</html>"##
    )
}

fn render_theme_dropdown_items() -> String {
    let mut html = String::with_capacity(DAISY_THEMES.len() * 140);
    for theme in DAISY_THEMES {
        let escaped = escape_html(theme);
        let _ = write!(
            html,
            r##"<li><input type="radio" name="theme-dropdown" class="theme-controller btn btn-sm btn-block btn-ghost justify-start capitalize" aria-label="{escaped}" value="{escaped}" /></li>"##
        );
    }
    html
}
