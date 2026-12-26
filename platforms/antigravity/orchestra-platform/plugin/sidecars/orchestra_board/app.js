/*
 * Orchestra Board Aux Pane frontend.
 * Polls /api/orchestra using ETag conditional snapshots and fetches lazy details
 * on demand for task logs and worktree diffs.
 */
(() => {
  const ACTIVE_POLL_MS = 1500;
  const IDLE_POLL_MS = 3500;
  const HIDDEN_POLL_MS = 30000;
  const $ = (id) => document.getElementById(id);

  const rawSearch =
    (typeof window.__ANTIGRAVITY_SIDECAR_SEARCH__ === 'string' &&
      window.__ANTIGRAVITY_SIDECAR_SEARCH__) ||
    location.search;
  const urlParams = new URLSearchParams(rawSearch);

  const state = {
    tab: urlParams.get('tab') || 'overview',
    scope: 'all', // 'all' | 'workspace'
    workspaces: [],
    etag: '',
    snap: null,
    lastOk: 0,
    timer: null,
    stickEvents: true,
    expandedTaskId: null,
    taskDetails: new Map(),     // taskId -> payload
    taskStreams: new Map(),     // taskId -> 'parsed' | 'stdout' | 'stderr'
    expandedWorktreeId: null,
    wtDiffMode: new Map(),      // worktreeId -> 'stat' | 'patch' | 'conflict_check'
    wtDiffCache: new Map(),     // `${worktreeId}:${mode}` -> payload
    filters: {
      taskSearch: '',
      taskWorker: '',
      taskStatus: '',
      wtSearch: '',
      wtStatus: '',
      evSearch: '',
      modelSearch: '',
      modelWorker: '',
      modelFreeOnly: false,
    },
  };

  // ---------- Theme synchronization ----------
  function syncScheme() {
    const bg = getComputedStyle(document.documentElement).getPropertyValue('--background').trim();
    const m = bg.match(/^#?([0-9a-f]{6})$/i) || bg.match(/rgba?\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)/i);
    if (!m) return;
    let r, g, b;
    if (m.length === 2) {
      const n = parseInt(m[1], 16);
      r = (n >> 16) & 255;
      g = (n >> 8) & 255;
      b = n & 255;
    } else {
      r = Number(m[1]);
      g = Number(m[2]);
      b = Number(m[3]);
    }
    const lum = (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255;
    document.documentElement.dataset.theme = lum < 0.45 ? 'dark' : 'light';
  }
  syncScheme();
  window.addEventListener('message', (ev) => {
    if (ev.data?.type === 'theme-change') {
      requestAnimationFrame(syncScheme);
    }
  });

  // ---------- Helpers ----------
  async function getJson(path) {
    const fetcher = window.sidecar?.fetch ? window.sidecar.fetch.bind(window.sidecar) : fetch;
    const res = await fetcher(path, { method: 'GET' });
    if (!res.ok) {
      let msg = `${path}: ${res.status}`;
      try {
        const body = await res.json();
        if (body?.message) msg = body.message;
      } catch {}
      throw new Error(msg);
    }
    return res.json();
  }

  function showToast(msg) {
    const el = $('toast');
    if (!el) return;
    el.textContent = msg;
    el.classList.remove('hidden');
    clearTimeout(showToast._t);
    showToast._t = setTimeout(() => el.classList.add('hidden'), 1800);
  }

  async function copyText(text, label = 'Copied') {
    try {
      await navigator.clipboard.writeText(text);
      showToast(label);
    } catch {
      showToast('Copy failed');
    }
  }

  function el(tag, attrs = {}, children = []) {
    const node = document.createElement(tag);
    for (const [k, v] of Object.entries(attrs)) {
      if (v === undefined || v === null) continue;
      if (k === 'class') node.className = v;
      else if (k === 'text') node.textContent = String(v);
      else if (k.startsWith('on') && typeof v === 'function') {
        node.addEventListener(k.slice(2).toLowerCase(), v);
      } else {
        node.setAttribute(k, String(v));
      }
    }
    for (const child of Array.isArray(children) ? children : [children]) {
      if (child === undefined || child === null) continue;
      node.appendChild(typeof child === 'string' ? document.createTextNode(child) : child);
    }
    return node;
  }

  function fmtDuration(sec) {
    if (sec === null || sec === undefined) return '—';
    const s = Math.round(Number(sec));
    if (s < 60) return `${s}s`;
    const m = Math.floor(s / 60);
    const rem = s % 60;
    if (m < 60) return `${m}m ${rem}s`;
    return `${Math.floor(m / 60)}h ${m % 60}m`;
  }

  function fmtClock(iso) {
    if (!iso) return '';
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return iso;
    return d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' });
  }

  function fmtCooldown(iso) {
    if (!iso) return '';
    const diff = Math.max(0, Math.round((new Date(iso).getTime() - Date.now()) / 1000));
    if (diff <= 0) return 'expiring';
    const m = Math.floor(diff / 60);
    const s = diff % 60;
    return m > 0 ? `${m}m ${s}s` : `${s}s`;
  }

  function statusClass(status) {
    if (status === 'RUNNING' || status === 'PREPARING') return { dot: 'running', pill: 'primary' };
    if (status === 'SUCCEEDED' || status === 'IDLE') return { dot: 'ok', pill: 'ok' };
    if (status === 'ACTIVE') return { dot: 'running', pill: 'primary' };
    if (status === 'CANCELLED') return { dot: 'warn', pill: 'warn' };
    if (['FAILED', 'TIMED_OUT', 'LOST', 'REJECTED', 'BROKEN'].includes(status)) {
      return { dot: 'err', pill: 'err' };
    }
    return { dot: 'muted', pill: '' };
  }

  // ---------- Tab navigation ----------
  const TAB_ORDER = ['overview', 'tasks', 'worktrees', 'events', 'models'];
  function selectTab(name, focusBtn = false) {
    if (!TAB_ORDER.includes(name)) name = 'overview';
    state.tab = name;
    for (const t of TAB_ORDER) {
      const btn = $(`tabbtn-${t}`);
      const panel = $(`tab-${t}`);
      const active = t === name;
      if (btn) {
        btn.classList.toggle('active', active);
        btn.setAttribute('aria-selected', active ? 'true' : 'false');
        btn.setAttribute('tabindex', active ? '0' : '-1');
        if (active && focusBtn) btn.focus();
      }
      if (panel) panel.classList.toggle('active', active);
    }
    renderCurrentTab();
  }

  document.querySelectorAll('.tab[data-tab]').forEach((btn) => {
    btn.addEventListener('click', () => selectTab(btn.dataset.tab));
    btn.addEventListener('keydown', (e) => {
      const idx = TAB_ORDER.indexOf(btn.dataset.tab);
      if (idx === -1) return;
      let nextIdx = -1;
      if (e.key === 'ArrowRight') nextIdx = (idx + 1) % TAB_ORDER.length;
      else if (e.key === 'ArrowLeft') nextIdx = (idx - 1 + TAB_ORDER.length) % TAB_ORDER.length;
      else if (e.key === 'Home') nextIdx = 0;
      else if (e.key === 'End') nextIdx = TAB_ORDER.length - 1;
      if (nextIdx !== -1) {
        e.preventDefault();
        selectTab(TAB_ORDER[nextIdx], true);
      }
    });
  });

  // ---------- Workspace scope integration ----------
  const scopeBtn = $('scope-toggle');
  function updateScopeButton() {
    if (!scopeBtn) return;
    if (!state.workspaces.length) {
      scopeBtn.classList.add('hidden');
      return;
    }
    scopeBtn.classList.remove('hidden');
    const isWs = state.scope === 'workspace';
    scopeBtn.classList.toggle('active', isWs);
    scopeBtn.textContent = isWs ? 'Current workspace' : 'All repos';
  }
  scopeBtn?.addEventListener('click', () => {
    state.scope = state.scope === 'all' ? 'workspace' : 'all';
    state.etag = '';
    updateScopeButton();
    pollNow();
  });

  if (window.sidecar?.workspace?.onDidChange) {
    window.sidecar.workspace.onDidChange((uris) => {
      state.workspaces = Array.isArray(uris) ? uris : [];
      if (!state.workspaces.length && state.scope === 'workspace') state.scope = 'all';
      state.etag = '';
      updateScopeButton();
      pollNow();
    });
  }

  // ---------- Lazy Detail Loaders ----------
  async function loadTaskDetail(taskId, force = false) {
    if (!force && state.taskDetails.has(taskId)) return;
    try {
      const detail = await getJson(`/api/orchestra/task?taskId=${encodeURIComponent(taskId)}&tailLines=140`);
      state.taskDetails.set(taskId, detail);
      if (state.expandedTaskId === taskId) renderTasks();
    } catch (err) {
      showToast(err.message);
    }
  }

  async function loadWorktreeDiff(worktreeId, mode = 'stat', force = false) {
    const key = `${worktreeId}:${mode}`;
    if (!force && state.wtDiffCache.has(key)) return;
    try {
      const diff = await getJson(
        `/api/orchestra/diff?worktreeId=${encodeURIComponent(worktreeId)}&mode=${encodeURIComponent(mode)}`
      );
      state.wtDiffCache.set(key, diff);
      if (state.expandedWorktreeId === worktreeId) renderWorktrees();
    } catch (err) {
      showToast(err.message);
    }
  }

  function openWorkspaceFile(repoPath, worktreePath, relPath) {
    const base = worktreePath || repoPath;
    if (!base || !relPath) return;
    const absPath = `${base.replace(/\/+$/, '')}/${relPath.replace(/^\/+/, '')}`;
    const uri = `file://${encodeURI(absPath)}`;
    if (window.sidecar?.ui?.toggleAuxPane) {
      window.sidecar.ui.toggleAuxPane({ tabType: 'fileView', uri });
    } else {
      copyText(absPath, 'Copied file path');
    }
  }

  // ---------- Render Header ----------
  function renderHeader() {
    const snap = state.snap;
    if (!snap) return;
    const { counts, capacity } = snap;

    try {
      if (window.sidecar?.ui?.setTabTitle) {
        window.sidecar.ui.setTabTitle(
          counts.running > 0 ? `Orchestra (${counts.running} running)` : 'Orchestra'
        );
      }
    } catch {}

    const liveEl = $('live');
    if (liveEl) {
      liveEl.classList.toggle('active', counts.running > 0);
      liveEl.classList.remove('error', 'paused');
      $('live-label').textContent = counts.running > 0 ? `Live · ${counts.running} active` : 'Live';
    }

    const meta = $('board-meta');
    meta.textContent = '';
    meta.append(
      el('span', { text: `${capacity.active_tasks}/${capacity.max_concurrent_tasks} slots active` }),
      el('span', { text: `${counts.total_tasks} tasks` }),
      el('span', { text: `${counts.active_worktrees + counts.idle_worktrees} worktrees` }),
      el('span', { text: `${counts.healthy_free_models} healthy free models` })
    );

    const ovBadge = $('tab-badge-overview');
    const alertsCount = counts.failed + snap.models.filter((m) => m.in_cooldown).length;
    if (alertsCount > 0) {
      ovBadge.textContent = String(alertsCount);
      ovBadge.classList.remove('hidden');
      ovBadge.classList.toggle('alert', counts.failed > 0);
    } else {
      ovBadge.classList.add('hidden');
    }

    $('tab-count-tasks').textContent = counts.total_tasks ? String(counts.total_tasks) : '';
    const wtTotal = snap.worktrees.length;
    $('tab-count-worktrees').textContent = wtTotal ? String(wtTotal) : '';
    $('tab-count-events').textContent = snap.events.length ? String(snap.events.length) : '';
    $('tab-count-models').textContent = counts.total_models ? String(counts.total_models) : '';
  }

  // ---------- Render Overview ----------
  function renderOverview() {
    const container = $('ov-content');
    const snap = state.snap;
    if (!container || !snap) return;
    container.textContent = '';

    const { capacity, health, counts, tasks, worktrees, models } = snap;
    const pct = capacity.max_concurrent_tasks > 0
      ? Math.min(100, Math.round((capacity.active_tasks / capacity.max_concurrent_tasks) * 100))
      : 0;

    // 1. Capacity & summary card
    container.appendChild(
      el('div', { class: 'card' }, [
        el('div', { class: 'card-header' }, [
          el('h2', { class: 'card-title', text: 'Orchestrator Capacity' }),
          el('span', { class: `pill ${capacity.available_slots > 0 ? 'ok' : 'warn'}`, text: `${capacity.available_slots} slots free` }),
        ]),
        el('div', { class: 'metrics-grid' }, [
          el('div', { class: 'metric-box' }, [
            el('div', { class: 'metric-label', text: 'Running' }),
            el('div', { class: 'metric-val', text: String(counts.running) }),
          ]),
          el('div', { class: 'metric-box' }, [
            el('div', { class: 'metric-label', text: 'Succeeded' }),
            el('div', { class: 'metric-val', text: String(counts.succeeded) }),
          ]),
          el('div', { class: 'metric-box' }, [
            el('div', { class: 'metric-label', text: 'Failed / Lost' }),
            el('div', { class: 'metric-val', text: String(counts.failed) }),
          ]),
          el('div', { class: 'metric-box' }, [
            el('div', { class: 'metric-label', text: 'Open Worktrees' }),
            el('div', { class: 'metric-val', text: String(worktrees.length) }),
          ]),
        ]),
        el('div', { class: 'slot-bar-wrap' }, [
          el('div', { class: 'slot-bar' }, el('div', { class: 'slot-bar-fill', style: `width: ${pct}%` })),
          el('span', { text: `${capacity.active_tasks} / ${capacity.max_concurrent_tasks}` }),
        ]),
      ])
    );

    // 2. Worker readiness card
    const gitOk = health.git?.binary_exists;
    const pills = [
      el('div', { class: 'health-pill' }, [
        el('span', { class: `dot ${gitOk ? 'ok' : 'err'}` }),
        el('strong', { text: 'git' }),
        el('span', { text: gitOk ? (health.git.version || 'ready') : 'missing' }),
      ]),
    ];
    for (const [name, info] of Object.entries(health.workers || {})) {
      const ok = info.binary_exists && info.healthy;
      pills.push(
        el('div', { class: 'health-pill', title: info.binary_path || '' }, [
          el('span', { class: `dot ${ok ? 'ok' : 'err'}` }),
          el('strong', { text: name }),
          el('span', { text: info.version || (ok ? 'ready' : 'unavailable') }),
        ])
      );
    }
    container.appendChild(
      el('div', { class: 'card' }, [
        el('div', { class: 'card-header' }, [
          el('h2', { class: 'card-title', text: 'Worker Binaries' }),
          el('span', { class: 'pill mono', text: snap.db_ready ? 'SQLite WAL live' : 'Awaiting first run' }),
        ]),
        el('div', { class: 'health-row' }, pills),
      ])
    );

    // 3. Attention strip (failures, cooldowns, dirty idle worktrees)
    const notices = [];
    for (const t of tasks.filter((x) => ['FAILED', 'TIMED_OUT', 'LOST', 'REJECTED'].includes(x.status)).slice(0, 4)) {
      notices.push(
        el('div', { class: 'notice-item err' }, [
          el('span', { text: `${t.worker} (${t.task_id}) · ${t.error_code || t.status}: ${t.error_summary || 'check logs'}` }),
          el('button', {
            type: 'button',
            class: 'ghost-btn',
            text: 'Inspect',
            onClick: () => {
              state.expandedTaskId = t.task_id;
              selectTab('tasks');
              loadTaskDetail(t.task_id);
            },
          }),
        ])
      );
    }
    for (const m of models.filter((x) => x.in_cooldown).slice(0, 3)) {
      notices.push(
        el('div', { class: 'notice-item' }, [
          el('span', { text: `Rate-limit cooldown: ${m.model_id} (${fmtCooldown(m.cooldown_until)} remaining)` }),
          el('button', { type: 'button', class: 'ghost-btn', text: 'Models', onClick: () => selectTab('models') }),
        ])
      );
    }
    for (const w of worktrees.filter((x) => x.status === 'IDLE' && (x.changed_files_count || 0) > 0).slice(0, 3)) {
      notices.push(
        el('div', { class: 'notice-item' }, [
          el('span', { text: `Ready for review: ${w.branch_name} (${w.changed_files_count} changed file(s))` }),
          el('button', {
            type: 'button',
            class: 'ghost-btn',
            text: 'Diff',
            onClick: () => {
              state.expandedWorktreeId = w.worktree_id;
              selectTab('worktrees');
              loadWorktreeDiff(w.worktree_id, state.wtDiffMode.get(w.worktree_id) || 'stat');
            },
          }),
        ])
      );
    }
    if (notices.length) {
      container.appendChild(
        el('div', { class: 'card' }, [
          el('div', { class: 'card-header' }, el('h2', { class: 'card-title', text: 'Attention & Review Queue' })),
          el('div', { class: 'stack-col' }, notices),
        ])
      );
    }

    // 4. Empty state OR active/recent tasks
    if (!tasks.length && !worktrees.length) {
      container.appendChild(
        el('div', { class: 'empty-state', 'data-testid': 'orchestra-empty-state' }, [
          el('p', { class: 'empty-title', text: 'No Orchestra worker runs recorded yet' }),
          el('p', {
            class: 'empty-body',
            text: 'Ask Antigravity to route a task to Codex or OpenCode, or run a parallel bake-off. Tasks, diffs, and audit events appear here live.',
          }),
        ])
      );
      return;
    }

    const recent = tasks.slice(0, 5);
    container.appendChild(
      el('div', { class: 'card' }, [
        el('div', { class: 'card-header' }, [
          el('h2', { class: 'card-title', text: counts.running > 0 ? 'Active & Recent Workers' : 'Recent Worker Runs' }),
          el('button', { type: 'button', class: 'ghost-btn', text: 'View all', onClick: () => selectTab('tasks') }),
        ]),
        el('div', { class: 'stack-col' }, recent.map((t) => renderTaskRow(t, false))),
      ])
    );
  }

  // ---------- Render Tasks ----------
  function renderTaskRow(task, expandable = true) {
    const sc = statusClass(task.status);
    const isExpanded = expandable && state.expandedTaskId === task.task_id;
    const opts = task.worker_options || {};
    const badges = [
      el('span', { class: `dot ${sc.dot}` }),
      el('span', { class: 'row-title', text: task.worker }),
      el('span', { class: `pill ${sc.pill}`, text: task.status }),
    ];
    if (task.model) badges.push(el('span', { class: 'pill mono', text: task.model }));
    if (opts.agent) badges.push(el('span', { class: 'pill', text: `agent:${opts.agent}` }));
    if (opts.sandbox) badges.push(el('span', { class: 'pill', text: opts.sandbox }));
    if (opts.reasoning_effort) badges.push(el('span', { class: 'pill', text: `effort:${opts.reasoning_effort}` }));
    if (task.read_only) badges.push(el('span', { class: 'pill warn', text: 'read-only' }));

    const isLive = task.status === 'RUNNING' || task.status === 'PREPARING';
    const subParts = [
      task.repo_name ? `repo:${task.repo_name}` : null,
      task.branch_name || task.worktree_id,
      fmtDuration(task.duration_sec),
      fmtClock(task.created_at),
    ].filter(Boolean);

    const card = el('div', { class: `row-card ${isLive ? 'running' : ''}` });
    const btn = el('button', {
      type: 'button',
      class: 'row-btn',
      'aria-expanded': isExpanded ? 'true' : 'false',
      onClick: () => {
        if (!expandable) {
          state.expandedTaskId = task.task_id;
          selectTab('tasks');
          loadTaskDetail(task.task_id);
          return;
        }
        state.expandedTaskId = isExpanded ? null : task.task_id;
        if (!isExpanded) loadTaskDetail(task.task_id, isLive);
        renderTasks();
      },
    }, [
      el('div', { class: 'row-top' }, badges),
      el('div', { class: 'row-sub' }, subParts.map((s) => el('span', { text: s }))),
      el('div', {
        class: `row-snippet ${isLive ? 'shimmer-text' : ''}`,
        text: task.summary || task.prompt_preview || task.task_id,
      }),
    ]);
    card.appendChild(btn);

    if (isExpanded) {
      const detail = state.taskDetails.get(task.task_id);
      const drawer = el('div', { class: 'drawer' });
      const stream = state.taskStreams.get(task.task_id) || 'parsed';

      const actions = el('div', { class: 'drawer-actions' }, [
        el('button', { type: 'button', class: 'ghost-btn', text: 'Copy task_id', onClick: () => copyText(task.task_id, 'Copied task_id') }),
        el('button', { type: 'button', class: 'ghost-btn', text: 'Copy worktree_id', onClick: () => copyText(task.worktree_id, 'Copied worktree_id') }),
        el('button', {
          type: 'button',
          class: 'ghost-btn',
          text: 'Open worktree diff',
          onClick: () => {
            state.expandedWorktreeId = task.worktree_id;
            selectTab('worktrees');
            loadWorktreeDiff(task.worktree_id, 'stat');
          },
        }),
        el('button', { type: 'button', class: 'ghost-btn', text: 'Refresh logs', onClick: () => loadTaskDetail(task.task_id, true) }),
      ]);
      drawer.appendChild(actions);

      if (!detail) {
        drawer.appendChild(el('div', { class: 'meta', text: 'Loading task prompt and logs…' }));
      } else {
        if (detail.prompt) {
          drawer.appendChild(el('div', {}, [
            el('div', { class: 'drawer-label', text: 'Prompt' }),
            el('pre', { text: detail.prompt }),
          ]));
        }

        const streamBar = el('div', { class: 'drawer-actions' }, ['parsed', 'stdout', 'stderr'].map((mode) =>
          el('button', {
            type: 'button',
            class: `chip-btn ${stream === mode ? 'active' : ''}`,
            text: mode,
            onClick: () => {
              state.taskStreams.set(task.task_id, mode);
              renderTasks();
            },
          })
        ));
        drawer.appendChild(streamBar);

        const bodyText =
          stream === 'parsed'
            ? (detail.final_message || detail.task.error_summary || '(no parsed output yet)')
            : stream === 'stdout'
              ? (detail.stdout_tail || '(stdout.log empty)')
              : (detail.stderr_tail || '(stderr.log empty)');
        drawer.appendChild(el('pre', { text: bodyText }));

        if (detail.events?.length) {
          drawer.appendChild(el('div', {}, [
            el('div', { class: 'drawer-label', text: 'State Transitions' }),
            el('div', { class: 'stack-col' }, detail.events.map((ev) =>
              el('div', { class: 'meta' }, [
                el('span', { class: 'pill mono', text: `${ev.from_status || 'NEW'} -> ${ev.to_status}` }),
                el('span', { text: ev.detail || '' }),
                el('span', { text: fmtClock(ev.created_at) }),
              ])
            )),
          ]));
        }
      }
      card.appendChild(drawer);
    }
    return card;
  }

  function renderTasks() {
    const list = $('tasks-list');
    const snap = state.snap;
    if (!list || !snap) return;
    list.textContent = '';

    const q = state.filters.taskSearch.toLowerCase();
    const filtered = snap.tasks.filter((t) => {
      if (state.filters.taskWorker && t.worker !== state.filters.taskWorker) return false;
      if (state.filters.taskStatus === 'active' && !['PREPARING', 'RUNNING'].includes(t.status)) return false;
      if (state.filters.taskStatus === 'failed' && !['FAILED', 'TIMED_OUT', 'LOST', 'REJECTED'].includes(t.status)) return false;
      if (['SUCCEEDED', 'CANCELLED'].includes(state.filters.taskStatus) && t.status !== state.filters.taskStatus) return false;
      if (q) {
        const hay = `${t.task_id} ${t.worker} ${t.model || ''} ${t.branch_name || ''} ${t.repo_name || ''} ${t.prompt_preview || ''} ${t.summary || ''}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });

    if (!filtered.length) {
      list.appendChild(
        el('div', { class: 'empty-state' }, [
          el('p', { class: 'empty-title', text: 'No matching tasks' }),
          el('p', { class: 'empty-body', text: 'Adjust your search/filter or wait for a newly dispatched task.' }),
        ])
      );
      return;
    }
    for (const t of filtered) list.appendChild(renderTaskRow(t, true));
  }

  // ---------- Render Worktrees ----------
  function renderWorktrees() {
    const list = $('worktrees-list');
    const snap = state.snap;
    if (!list || !snap) return;
    list.textContent = '';

    const q = state.filters.wtSearch.toLowerCase();
    const filtered = snap.worktrees.filter((w) => {
      if (state.filters.wtStatus && w.status !== state.filters.wtStatus) return false;
      if (q) {
        const hay = `${w.worktree_id} ${w.branch_name} ${w.repo_name} ${(w.detected_stacks || []).join(' ')}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });

    if (!filtered.length) {
      list.appendChild(
        el('div', { class: 'empty-state' }, [
          el('p', { class: 'empty-title', text: 'No active or idle worktrees' }),
          el('p', { class: 'empty-body', text: 'Isolated orchestra/* worktrees appear here once prepared.' }),
        ])
      );
      return;
    }

    for (const w of filtered) {
      const sc = statusClass(w.status);
      const isExpanded = state.expandedWorktreeId === w.worktree_id;
      const mode = state.wtDiffMode.get(w.worktree_id) || 'stat';
      const diffKey = `${w.worktree_id}:${mode}`;
      const diffData = state.wtDiffCache.get(diffKey);

      const card = el('div', { class: `row-card ${w.status === 'ACTIVE' ? 'running' : ''}` });
      const topBadges = [
        el('span', { class: `dot ${sc.dot}` }),
        el('span', { class: 'row-title', text: w.branch_name }),
        el('span', { class: `pill ${sc.pill}`, text: w.status }),
        el('span', { class: 'pill mono', text: w.repo_name }),
      ];
      if (w.changed_files_count !== null && w.changed_files_count !== undefined) {
        topBadges.push(
          el('span', {
            class: `pill ${w.changed_files_count > 0 ? 'warn' : ''}`,
            text: `${w.changed_files_count} dirty`,
          })
        );
      }
      for (const st of w.detected_stacks || []) {
        topBadges.push(el('span', { class: 'pill', text: st }));
      }

      const btn = el('button', {
        type: 'button',
        class: 'row-btn',
        'aria-expanded': isExpanded ? 'true' : 'false',
        onClick: () => {
          state.expandedWorktreeId = isExpanded ? null : w.worktree_id;
          if (!isExpanded) loadWorktreeDiff(w.worktree_id, mode, true);
          renderWorktrees();
        },
      }, [
        el('div', { class: 'row-top' }, topBadges),
        el('div', { class: 'row-sub' }, [
          el('span', { text: w.worktree_id }),
          el('span', { text: `base ${(w.base_commit_sha || '').slice(0, 8)}` }),
          w.active_task_id ? el('span', { text: `locked by ${w.active_task_id}` }) : null,
          !w.exists_on_disk ? el('span', { class: 'pill err', text: 'missing on disk' }) : null,
        ]),
      ]);
      card.appendChild(btn);

      if (isExpanded) {
        const drawer = el('div', { class: 'drawer' });
        drawer.appendChild(
          el('div', { class: 'drawer-actions' }, [
            el('button', { type: 'button', class: 'ghost-btn', text: 'Copy worktree_id', onClick: () => copyText(w.worktree_id, 'Copied worktree_id') }),
            el('button', { type: 'button', class: 'ghost-btn', text: 'Copy path', onClick: () => copyText(w.worktree_path, 'Copied worktree path') }),
            ...['stat', 'patch', 'conflict_check'].map((m) =>
              el('button', {
                type: 'button',
                class: `chip-btn ${mode === m ? 'active' : ''}`,
                text: m,
                onClick: () => {
                  state.wtDiffMode.set(w.worktree_id, m);
                  loadWorktreeDiff(w.worktree_id, m, true);
                  renderWorktrees();
                },
              })
            ),
          ])
        );

        if (!diffData) {
          drawer.appendChild(el('div', { class: 'meta', text: `Loading ${mode} diff…` }));
        } else {
          drawer.appendChild(
            el('div', { class: 'meta' }, [
              el('span', { text: diffData.summary || '' }),
              diffData.has_conflicts === true ? el('span', { class: 'pill err', text: 'Conflict risk' }) : null,
              diffData.has_conflicts === false ? el('span', { class: 'pill ok', text: 'Clean merge check' }) : null,
            ])
          );
          if (diffData.files?.length) {
            drawer.appendChild(
              el('div', {}, [
                el('div', { class: 'drawer-label', text: 'Changed Files (click to open in pane)' }),
                el('div', { class: 'file-list' }, diffData.files.slice(0, 40).map((f) =>
                  el('div', { class: 'file-row' }, [
                    el('span', { class: 'pill mono', text: f.status }),
                    el('button', {
                      type: 'button',
                      class: 'file-link',
                      text: f.path,
                      onClick: () => openWorkspaceFile(w.repo_path, w.worktree_path, f.path),
                    }),
                  ])
                )),
              ])
            );
          }
          if (mode === 'patch' && diffData.patch) {
            const box = el('div', { class: 'patch-box' });
            for (const line of diffData.patch.split('\n')) {
              let cls = 'diff-line';
              if (line.startsWith('+') && !line.startsWith('+++')) cls += ' diff-add';
              else if (line.startsWith('-') && !line.startsWith('---')) cls += ' diff-del';
              else if (line.startsWith('@@')) cls += ' diff-hunk';
              box.appendChild(el('div', { class: cls, text: line || ' ' }));
            }
            drawer.appendChild(box);
          }
        }
        card.appendChild(drawer);
      }
      list.appendChild(card);
    }
  }

  // ---------- Render Events ----------
  function renderEvents() {
    const feed = $('events-feed');
    const snap = state.snap;
    if (!feed || !snap) return;
    feed.textContent = '';

    const q = state.filters.evSearch.toLowerCase();
    const filtered = snap.events.filter((ev) => {
      if (!q) return true;
      const hay = `${ev.seq} ${ev.task_id} ${ev.worker} ${ev.to_status} ${ev.detail || ''} ${ev.branch_name || ''}`.toLowerCase();
      return hay.includes(q);
    });

    if (!filtered.length) {
      feed.appendChild(
        el('div', { class: 'empty-state' }, [
          el('p', { class: 'empty-title', text: 'No lifecycle events yet' }),
          el('p', { class: 'empty-body', text: 'Every task acquisition, PID launch, exit, cancellation, or timeout logs here.' }),
        ])
      );
      return;
    }

    for (const ev of filtered) {
      const sc = statusClass(ev.to_status);
      feed.appendChild(
        el('div', { class: 'ev-row' }, [
          el('span', { class: 'ev-seq', text: `#${ev.seq}` }),
          el('div', { class: 'ev-body' }, [
            el('div', { class: 'row-top' }, [
              el('strong', { text: ev.worker }),
              el('span', { class: `pill ${sc.pill}`, text: `${ev.from_status || 'NEW'} → ${ev.to_status}` }),
              el('span', { class: 'pill mono', text: ev.task_id }),
              ev.branch_name ? el('span', { class: 'meta', text: ev.branch_name }) : null,
            ]),
            ev.detail ? el('div', { class: 'row-sub', text: ev.detail }) : null,
          ]),
          el('span', { class: 'ev-time', text: fmtClock(ev.created_at) }),
        ])
      );
    }

    if (state.stickEvents && state.tab === 'events') {
      requestAnimationFrame(() => {
        window.scrollTo({ top: document.documentElement.scrollHeight });
      });
    }
  }

  // ---------- Render Models ----------
  function renderModels() {
    const list = $('models-list');
    const snap = state.snap;
    if (!list || !snap) return;
    list.textContent = '';

    const q = state.filters.modelSearch.toLowerCase();
    const filtered = snap.models.filter((m) => {
      if (state.filters.modelWorker && m.worker !== state.filters.modelWorker) return false;
      if (state.filters.modelFreeOnly && !m.is_free) return false;
      if (q) {
        const hay = `${m.worker} ${m.model_id} ${m.provider}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });

    if (!filtered.length) {
      list.appendChild(
        el('div', { class: 'empty-state' }, [
          el('p', { class: 'empty-title', text: 'No cached models found' }),
          el('p', { class: 'empty-body', text: 'Ask Antigravity to run model_catalog_refresh to populate OpenCode and Codex models.' }),
        ])
      );
      return;
    }

    for (const m of filtered) {
      const badges = [
        el('span', { class: `dot ${m.healthy ? 'ok' : m.in_cooldown ? 'warn' : 'err'}` }),
        el('span', { class: 'row-title mono', text: m.model_id }),
        el('span', { class: 'pill', text: m.worker }),
      ];
      if (m.is_free) badges.push(el('span', { class: 'pill ok', text: '$0 free' }));
      if (m.in_cooldown) badges.push(el('span', { class: 'pill warn', text: `cooldown ${fmtCooldown(m.cooldown_until)}` }));
      else if (!m.is_available) badges.push(el('span', { class: 'pill err', text: 'unavailable' }));
      for (const r of (m.reasoning_levels || []).slice(0, 6)) {
        badges.push(el('span', { class: 'pill', text: r }));
      }

      list.appendChild(
        el('div', { class: 'row-card' }, [
          el('button', {
            type: 'button',
            class: 'row-btn',
            onClick: () => copyText(m.model_id, `Copied ${m.model_id}`),
          }, [
            el('div', { class: 'row-top' }, badges),
            el('div', { class: 'row-sub' }, [
              el('span', { text: `provider: ${m.provider}` }),
              el('span', { text: `synced: ${fmtClock(m.last_synced_at)}` }),
            ]),
          ]),
        ])
      );
    }
  }

  function renderCurrentTab() {
    if (!state.snap) return;
    if (state.tab === 'overview') renderOverview();
    else if (state.tab === 'tasks') renderTasks();
    else if (state.tab === 'worktrees') renderWorktrees();
    else if (state.tab === 'events') renderEvents();
    else if (state.tab === 'models') renderModels();
  }

  // ---------- Filter bindings ----------
  $('t-search')?.addEventListener('input', (e) => { state.filters.taskSearch = e.target.value; renderTasks(); });
  $('t-worker')?.addEventListener('change', (e) => { state.filters.taskWorker = e.target.value; renderTasks(); });
  $('t-status')?.addEventListener('change', (e) => { state.filters.taskStatus = e.target.value; renderTasks(); });
  $('w-search')?.addEventListener('input', (e) => { state.filters.wtSearch = e.target.value; renderWorktrees(); });
  $('w-status')?.addEventListener('change', (e) => { state.filters.wtStatus = e.target.value; renderWorktrees(); });
  $('e-search')?.addEventListener('input', (e) => { state.filters.evSearch = e.target.value; renderEvents(); });
  $('e-autoscroll')?.addEventListener('change', (e) => {
    state.stickEvents = e.target.checked;
    if (state.stickEvents) renderEvents();
  });
  $('m-search')?.addEventListener('input', (e) => { state.filters.modelSearch = e.target.value; renderModels(); });
  $('m-worker')?.addEventListener('change', (e) => { state.filters.modelWorker = e.target.value; renderModels(); });
  $('m-free')?.addEventListener('change', (e) => { state.filters.modelFreeOnly = e.target.checked; renderModels(); });

  const jumpBtn = $('jump-latest');
  window.addEventListener('scroll', () => {
    if (state.tab !== 'events') {
      jumpBtn?.classList.add('hidden');
      return;
    }
    const nearBottom = window.innerHeight + window.scrollY >= document.documentElement.scrollHeight - 40;
    state.stickEvents = nearBottom;
    if ($('e-autoscroll')) $('e-autoscroll').checked = nearBottom;
    jumpBtn?.classList.toggle('hidden', nearBottom);
  });
  jumpBtn?.addEventListener('click', () => {
    state.stickEvents = true;
    if ($('e-autoscroll')) $('e-autoscroll').checked = true;
    window.scrollTo({ top: document.documentElement.scrollHeight, behavior: 'smooth' });
  });

  // ---------- Polling Loop ----------
  function scheduleNext() {
    clearTimeout(state.timer);
    const delay = document.hidden
      ? HIDDEN_POLL_MS
      : (state.snap?.counts?.running || 0) > 0
        ? ACTIVE_POLL_MS
        : IDLE_POLL_MS;
    state.timer = setTimeout(pollNow, delay);
  }

  async function pollNow() {
    clearTimeout(state.timer);
    try {
      const qs = new URLSearchParams();
      if (state.etag) qs.set('etag', state.etag);
      qs.set('scope', state.scope);
      if (state.workspaces.length) qs.set('workspaces', state.workspaces.join(','));
      const data = await getJson(`/api/orchestra?${qs.toString()}`);

      $('loading')?.classList.add('hidden');
      $('board')?.classList.remove('hidden');
      state.lastOk = Date.now();

      if (!data.unchanged) {
        state.etag = data.etag || '';
        state.snap = data;
        renderHeader();
        renderCurrentTab();
        if (state.expandedTaskId) {
          const active = data.tasks.find((t) => t.task_id === state.expandedTaskId && !t.is_terminal);
          if (active) loadTaskDetail(active.task_id, true);
        }
      }
    } catch (err) {
      const liveEl = $('live');
      if (liveEl) {
        liveEl.classList.add('error');
        $('live-label').textContent = 'Reconnecting';
      }
    } finally {
      scheduleNext();
    }
  }

  document.addEventListener('visibilitychange', () => {
    if (!document.hidden) pollNow();
  });

  selectTab(state.tab);
  pollNow();
})();
