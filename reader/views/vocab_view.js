/**
 * views/vocab_view.js —— 生词本 (I-B)
 * 列表 + 搜索 + 统计 + 删除 + 导出 JSON; profile 隔离
 */
(function (global) {
  'use strict';

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  class VocabView {
    constructor(store) {
      this.store = store;
      this.profileId = 'default';
      this.entries = [];
      this.filter = 'all'; // all | new | learning | review | mastered
      this.selected = new Set(); // H3: 批量选择的 lemma
      this.router = null; // 由 main.js setRouter 注入
    }

    /** L3 (2026-08-11): 注入路由实例 —— 「开始复习」需要"同路由强制重渲染"进专注模式 */
    setRouter(router) {
      this.router = router;
    }

    render(container) {
      container.innerHTML = '';
      const wrap = el('div', 'vocab-view');
      // F27 (2026-08-08): .aidu-data 备份/恢复 —— 用户需求 item 9 的 UI 出口,
      // 此前 transfer_export/import 命令注册了但零前端调用。
      const backupBtn = el('button', 'btn-small', '备份');
      backupBtn.title = '导出词典+生词为 .aidu-data 文件, 可跨设备迁移/恢复';
      backupBtn.onclick = () => this._backup();
      const restoreBtn = el('button', 'btn-small', '恢复');
      restoreBtn.title = '从 .aidu-data 备份文件恢复词典与生词 (按时间合并, 新的覆盖旧的)';
      restoreBtn.onclick = () => this._restore();
      const exportBtn = el('button', 'btn-small', '导出 JSON');
      exportBtn.onclick = () => this._export();
      // K19 (2026-08-14): 项目自己实现了完整的 SM-2 变体 SRS, 但生词本数据出不去这个软件——
      // 想用 Anki 桌面/手机 app 复习, 或者单纯想要一份人可读的表格, 都做不到。CSV(Front/
      // Back/Example 三列)是 Anki 导入向导原生支持的格式, 不用额外写 .apkg 打包逻辑。
      const csvBtn = el('button', 'btn-small', '导出 CSV (Anki)');
      csvBtn.title = 'Front/Back/Example 三列 CSV, 可直接用 Anki「文件→导入」读取';
      csvBtn.onclick = () => this._exportCsv();
      // K32 (2026-08-15): 存量补齐发音 —— 遍历当前列表所有词后台预生成缓存(幂等, 已有缓存自动跳过)
      const pregenBtn = el('button', 'btn-small', '补全发音');
      pregenBtn.title = '为生词本所有词后台预生成发音缓存 (幂等, 已有缓存的词自动跳过)';
      pregenBtn.onclick = () => this._backfillPronunciations();
      // L5 (2026-08-11): 页头工具条 —— 按钮成组靠右、组内间距固定, 不再被 space-between 撑开。
      const header = global.AiduPageToolbar
        ? global.AiduPageToolbar.build('生词本', [backupBtn, restoreBtn, exportBtn, csvBtn, pregenBtn])
        : (() => {
            const h = el('div', 'page-header');
            h.appendChild(el('h1', null, '生词本'));
            h.append(backupBtn, restoreBtn, exportBtn, csvBtn, pregenBtn);
            return h;
          })();
      wrap.appendChild(header);

      // 搜索 + 筛选
      const toolbar = el('div', 'vocab-toolbar');
      const searchInput = el('input', 'prep-input');
      searchInput.placeholder = '搜索生词…';
      searchInput.oninput = () => this._renderList();
      const filterSel = el('select', 'prep-select');
      ['all:全部', 'new:新词', 'learning:学习中', 'review:复习中', 'mastered:已掌握'].forEach(f => {
        const opt = el('option', null, f.split(':')[1]);
        opt.value = f.split(':')[0];
        filterSel.appendChild(opt);
      });
      filterSel.onchange = () => { this.filter = filterSel.value; this._renderList(); };
      const statsEl = el('span', 'vocab-stats');
      toolbar.append(searchInput, filterSel, statsEl);
      // H5 (2026-08-11): 按词频批量剔除 —— 一次性收拾存量 (either/lead 这类高频词不该背)。
      // dry-run 先给数字, 确认后执行 (后端备份 + 单事务)。
      const freqBtn = el('button', 'btn-small', '剔除最常见词');
      freqBtn.title = '把最常见的高频词 (either/lead/...) 批量移出生词本 —— 5.4 小时队列里一半是这类词, 毁掉复习。先预览将影响多少条, 确认后才删。';
      freqBtn.onclick = () => this._removeCommonWords();
      toolbar.appendChild(freqBtn);
      // H4 (2026-08-11): 存量打散 —— 首次导入的 1424 词 next_review 全在过去, 今日队列 1291 词
      // ≈323 分钟。按加入顺序摊到未来 N 天 (每天 ~40 词), 而不是全堆在今天。先 H5 剔词再打散。
      const spreadBtn = el('button', 'btn-small', '打散存量到期');
      spreadBtn.title = '把已到期的存量词 (next_review 在过去) 按加入顺序摊到未来 N 天, 今天只留每日可承受量。5.4 小时 → 约 40 分钟/天。';
      spreadBtn.onclick = () => this._spreadBacklog();
      toolbar.appendChild(spreadBtn);
      wrap.appendChild(toolbar);

      const listEl = el('div', 'vocab-list');
      wrap.appendChild(listEl);
      // H3: 批量选择条 (勾选词后出现, 在词表上方)
      const batchBar = el('div', 'vocab-batch-bar hidden');
      wrap.insertBefore(batchBar, listEl);
      this.batchBarEl = batchBar;
      // M7 R34: 近 14 天每日新增条形图 (坚持可见)
      this.chartEl = el('div', 'vocab-chart-wrap');
      wrap.insertBefore(this.chartEl, listEl);
      // H1 (2026-08-11): 生词本 = 上半「今日队列」卡 + 下半「词表」。
      // 点「开始复习」进入专注模式 (隐藏顶栏与词表, 只留三栏)。
      const todayCard = el('div', 'vocab-today-card');
      wrap.insertBefore(todayCard, listEl);
      this.todayCardEl = todayCard;
      container.appendChild(wrap);

      this.searchInput = searchInput;
      this.filterSel = filterSel;
      this.listEl = listEl;
      this.statsEl = statsEl;
      this._load();
    }

    /** H1: 今日队列卡 —— 上半 (N 词待复习 + 开始复习), 数据来自 review core 同规则 */
    _renderTodayCard() {
      if (!this.todayCardEl) return;
      const now = Date.now();
      const q = global.AiduReviewCore ? global.AiduReviewCore.buildQueue(this.entries, now) : null;
      const due = q ? (q.counts.review || 0) + (q.counts.learning || 0) + (q.counts.new || 0) : this.entries.length;
      const estMin = Math.ceil((q ? q.order.length : 0) * 15 / 60);
      this.todayCardEl.innerHTML = '';
      const head = el('div', 'vocab-today-head');
      head.appendChild(el('div', 'vocab-today-title', '今日队列'));
      const meta = el('span', 'vocab-today-meta', `${due} 词待复习${estMin ? ' · 约 ' + estMin + ' 分钟' : ''}`);
      head.appendChild(meta);
      this.todayCardEl.appendChild(head);
      const startBtn = el('button', 'btn-primary', '开始复习');
      startBtn.title = '进入专注模式: 隐藏顶栏与词表, 只留三栏; Esc 退出, 进度保留';
      startBtn.onclick = () => {
        if (this.store) {
          // M2 (2026-08-12) 真凶: 这里曾写 global.AiduStore.set(...) —— global.AiduStore
          // 是**类** (app/store.js: global.AiduStore = Store), 类上没有实例方法 set,
          // 一点「开始复习」就抛 TypeError, 路由根本没走到 → 点了没反应。
          // 视图持有 store 实例 (构造注入), 直接 this.store.set。
          this.store.set({ reviewFocus: true });
          // L3 (2026-08-11): 不能再靠 location.hash 赋同值触发路由 —— 当前 hash 已经就是
          // #/vocab, 赋同值不触发 hashchange, 点「开始复习」就什么都不发生。
          // 直接走 router.navigate('vocab') (同路由时强制 dispatch 重渲染进专注模式)。
          if (this.router) {
            this.router.navigate('vocab');
          } else {
            // 兜底: 无路由引用时主动派发一次 hashchange 模拟 (旧实现完全不动)
            window.dispatchEvent(new Event('hashchange'));
          }
        } else {
          window.location.hash = '#/review';
        }
      };
      startBtn.disabled = due === 0;
      this.todayCardEl.appendChild(startBtn);
    }

    _load() {
      // M 系列: 走 service (生词本数据源是 vocab_all)
      AiduDictionaryService.vocabAll(this.profileId).then((res) => {
        if (!res.ok) {
          // E7: 错误文本不拼进 innerHTML, 用 textContent
          this.listEl.textContent = '';
          const errBox = document.createElement('div');
          errBox.className = 'global-error';
          errBox.textContent = '加载失败: ' + res.error;
          this.listEl.appendChild(errBox);
          return;
        }
        this.entries = res.data || [];
        this._renderStats();
        this._renderChart();
        this._renderTodayCard();
        this._renderList();
      });
    }

    /** M7 R34: 近 14 天每日新增条形图 (纯 CSS, 无图表库) */
    _renderChart() {
      if (!this.chartEl) return;
      this.chartEl.innerHTML = '';
      if (!this.entries.length) return;
      const buckets = AiduVocabStats.dailyBuckets(this.entries, 14);
      const max = Math.max(1, ...buckets.map((b) => b.count));
      const chart = el('div', 'vocab-chart');
      chart.title = '近 14 天每日新增生词';
      // 阶段6 设计交付 §04: 只有当天用强调色, 其余中性灰 (一屏一色)。
      // dailyBuckets 最后一个元素就是今天 (i=0)。
      buckets.forEach((b, bi) => {
        const bar = el('div', 'vocab-chart-bar');
        if (bi === buckets.length - 1) bar.classList.add('today');
        bar.style.height = Math.max(2, Math.round((b.count / max) * 42)) + 'px';
        bar.title = new Date(b.day).toLocaleDateString() + ' 新增 ' + b.count;
        chart.appendChild(bar);
      });
      this.chartEl.appendChild(chart);
    }

    _renderStats() {
      const total = this.entries.length;
      const counts = { new: 0, learning: 0, review: 0, mastered: 0 };
      this.entries.forEach((e) => { counts[e.stage] = (counts[e.stage] || 0) + 1; });
      // M7 R5: 掌握度概览 —— 四阶段计数 pill, 让"学到哪了"可见
      this.statsEl.innerHTML = '';
      this.statsEl.textContent = `共 ${total} 词 · `;
      const stages = [['new', '新词', 's-new'], ['learning', '学习中', 's-learning'],
        ['review', '复习中', 's-review'], ['mastered', '已掌握', 's-mastered']];
      stages.forEach(([k, l, cls]) => {
        const pill = el('span', 'vocab-stage-pill ' + cls, `${l} ${counts[k] || 0}`);
        this.statsEl.appendChild(pill);
      });
    }

    _renderList() {
      const q = (this.searchInput.value || '').toLowerCase();
      const filter = this.filter;
      // H3 (2026-08-11): 「已掌握」默认不在「全部」里占位 —— 设计的筛选本就把它单列。
      // "全部" = 还在学/还没学的词; 已掌握只通过"已掌握"筛选看。
      const items = this.entries.filter(e => {
        if (filter === 'all') {
          if (e.stage === 'mastered') return false;
        } else if (e.stage !== filter) return false;
        if (q && !(e.word + ' ' + e.meaning).toLowerCase().includes(q)) return false;
        return true;
      });
      this.listEl.innerHTML = '';
      // H3: 批量选择条 (勾选词后出现)
      this._renderBatchBar();
      if (!items.length) {
        // 苹果级空态: 三步引导 (下一步做什么)
        const empty = el('div', 'book-empty',
          this.entries.length === 0
            ? '生词本还是空的。三步加入生词:'
            : (filter === 'all' && this.entries.every((e) => e.stage === 'mastered'))
              ? '全部词都已掌握 🎉 用「已掌握」筛选回顾。'
              : '没有符合条件的生词。');
        if (this.entries.length === 0) {
          const steps = el('div', 'vocab-steps');
          ['① 打开一本就绪的书', '② 点句子里的单词, 查看释义', '③ 点"加入生词本"'].forEach(s => {
            steps.appendChild(el('div', 'vocab-step', s));
          });
          const goRead = el('button', 'btn-small btn-primary', '去书库选书');
          goRead.onclick = () => { window.location.hash = '#/library'; };
          const wrap2 = el('div', 'prep-empty');
          wrap2.append(empty, steps, goRead);
          this.listEl.appendChild(wrap2);
        } else {
          this.listEl.appendChild(empty);
        }
        return;
      }
      items.forEach(e => {
        // H3: 单行压缩 —— 词 · 释义 · 阶段 · 到期; 原句默认收起 (点行展开)。
        const row = el('div', 'vocab-row' + (this.selected.has(e.lemma) ? ' selected' : ''));
        const head = el('div', 'vocab-row-head');
        const check = el('input', 'vocab-check');
        check.type = 'checkbox';
        check.checked = this.selected.has(e.lemma);
        check.title = '批量选择';
        check.onclick = (ev) => { ev.stopPropagation(); this._toggleSelect(e.lemma); };
        const word = el('span', 'vocab-word', e.word);
        const meaning = el('span', 'vocab-meaning', e.meaning || '—');
        const stageLabel = { new: '新词', learning: '学习中', review: '复习中', mastered: '已掌握' }[e.stage] || e.stage;
        const stage = el('span', 'vocab-stage', stageLabel);
        const added = el('span', 'vocab-added',
          new Date(e.added_at || Date.now()).toLocaleDateString());
        // H3: 行尾 ⋯ 菜单 (维护动作): 移出生词本 / 标记已掌握 / 编辑释义 / 在阅读器中打开
        const menuBtn = el('button', 'vocab-menu-btn', '⋯');
        menuBtn.setAttribute('aria-label', '更多操作');
        menuBtn.title = '更多操作';
        menuBtn.onclick = (ev) => { ev.stopPropagation(); this._openRowMenu(e, row); };
        head.append(check, word, meaning, stage, added, menuBtn);
        row.appendChild(head);
        // 原句: 默认收起 (点行展开)
        const hasCtx = e.context && String(e.context).trim();
        if (hasCtx) {
          const ctx = el('div', 'vocab-context collapsed', String(e.context).trim());
          row.appendChild(ctx);
          head.onclick = () => {
            row.classList.toggle('expanded');
            ctx.classList.toggle('collapsed');
          };
        } else {
          head.onclick = () => row.classList.toggle('expanded');
        }
        this.listEl.appendChild(row);
      });
    }

    /** H3: 批量选择条 —— 勾选词后出现: 批量移出 / 批量标记已掌握 */
    _renderBatchBar() {
      if (!this.batchBarEl) return;
      if (!this.selected.size) { this.batchBarEl.classList.add('hidden'); return; }
      this.batchBarEl.classList.remove('hidden');
      this.batchBarEl.innerHTML = '';
      this.batchBarEl.appendChild(el('span', 'vocab-batch-count', `已选 ${this.selected.size} 词`));
      const removeBtn = el('button', 'btn-small btn-danger', '批量移出');
      removeBtn.onclick = () => {
        AiduModal.confirm({
          title: `移出 ${this.selected.size} 个生词?`,
          message: '这些词将从生词本移除。',
          confirmText: '移出',
          danger: true,
          onConfirm: () => this._batchAction((lemma) => {
            const entry = this.entries.find((e) => e.lemma === lemma);
            return AiduDictionaryService.vocabRemove(this.profileId, lemma, entry && entry.lang);
          }),
        });
      };
      const masterBtn = el('button', 'btn-small', '批量标记已掌握');
      masterBtn.onclick = () => {
        AiduModal.confirm({
          title: `把 ${this.selected.size} 个词标记为已掌握?`,
          message: '已掌握的词不再进今日队列, 可在筛选里查看。',
          confirmText: '标记',
          onConfirm: () => this._batchAction((lemma) => {
            const entry = this.entries.find((e) => e.lemma === lemma);
            if (!entry) return Promise.resolve({ ok: true });
            const now = Date.now();
            const updated = Object.assign({}, entry, {
              stage: 'mastered', updated_at: now, next_review: now + 30 * 86400000,
            });
            return AiduDictionaryService.srsRestore(this.profileId, updated);
          }),
        });
      };
      const clearBtn = el('button', 'btn-small', '取消选择');
      clearBtn.onclick = () => { this.selected.clear(); this._renderList(); };
      this.batchBarEl.append(removeBtn, masterBtn, clearBtn);
    }

    /** H3: 批量动作顺序执行, 完成后重载 */
    async _batchAction(fn) {
      const lemmas = Array.from(this.selected);
      let succeeded = 0;
      let failed = 0;
      let lastErr = '';
      for (const l of lemmas) {
        try {
          const r = await fn(l);
          if (r && r.ok) succeeded += 1;
          else { failed += 1; lastErr = (r && r.error) || '未知错误'; }
        } catch (err) {
          failed += 1;
          lastErr = (err && err.message) || String(err);
        }
      }
      this.selected.clear();
      if (failed > 0 && succeeded === 0) {
        AiduToast.show('批量操作失败: ' + lastErr, 'error');
      } else if (failed > 0) {
        AiduToast.show(`已处理 ${succeeded} 词，${failed} 词失败 (${lastErr})`, 'error');
      } else {
        AiduToast.show(`已处理 ${succeeded} 词`, 'success');
      }
      this._load();
    }

    _toggleSelect(lemma) {
      if (this.selected.has(lemma)) this.selected.delete(lemma);
      else this.selected.add(lemma);
      this._renderList();
    }

    /** H3: 行尾 ⋯ 菜单 —— 维护动作不进满宽按钮 */
    _openRowMenu(e, row) {
      const ov = document.createElement('div');
      ov.className = 'modal-overlay';
      const box = document.createElement('div');
      box.className = 'vocab-menu';
      box.setAttribute('role', 'menu');
      const items = [
        // K29 (2026-08-14, 用户拍板): 生词本发音走本地 TTS 常驻守护(与正文朗读同一
        // 引擎), 不是浏览器系统机械音。异步合成(可能要等守护冷启动), 按钮禁用+文案
        // 变化给出反馈, 不是点了没反应。
        ['🔊 发音', () => this._playPronunciation(e.word)],
        ['移出生词本', () => {
          AiduModal.confirm({
            title: `删除生词 ${e.word}?`,
            message: '这个词将从生词本移除。',
            confirmText: '删除', danger: true,
            onConfirm: () => AiduDictionaryService.vocabRemove(this.profileId, e.lemma, e.lang || 'en')
              .then((r) => {
                if (!r || !r.ok) { AiduToast.show('移出失败: ' + ((r && r.error) || ''), 'error'); return; }
                this._load();
                AiduToast.show('已移出 ' + e.word, 'info');
              }),
          });
        }],
        ['标记已掌握', () => {
          const now = Date.now();
          const updated = Object.assign({}, e, { stage: 'mastered', updated_at: now, next_review: now + 30 * 86400000 });
          AiduDictionaryService.srsRestore(this.profileId, updated).then((r) => {
            if (!r.ok) { AiduToast.show('失败: ' + r.error, 'error'); return; }
            AiduToast.show('已标记已掌握: ' + e.word, 'success');
            this._load();
          });
        }],
        ['编辑释义', () => {
          const input = document.createElement('input');
          input.type = 'text';
          input.value = e.meaning || '';
          const m = global.AiduModal.confirm({
            title: `编辑释义: ${e.word}`,
            message: '',
            confirmText: '保存',
            onConfirm: () => {
              const updated = Object.assign({}, e, { meaning: input.value, updated_at: Date.now() });
              return AiduDictionaryService.srsRestore(this.profileId, updated).then((r) => {
                if (r.ok) { AiduToast.show('释义已更新', 'success'); this._load(); }
                return r;
              });
            },
          });
          const msg = m.box && m.box.querySelector('.modal-message');
          if (msg) { msg.textContent = ''; msg.appendChild(input); input.focus(); }
        }],
        ['在阅读器中打开', () => {
          if (!e.edition_id) { AiduToast.show('这个词没有来源定位, 无法打开', 'info'); return; }
          // M2 (2026-08-12): 用 store 实例 (this.store) 而非 global.AiduStore (那是类, 没有 set)
          if (this.store) {
            this.store.set({ currentBook: { id: e.edition_id, title: e.edition_id } });
            this.store.set({ readerBackRoute: 'vocab' });
            this.store.set({ vocabJump: { chapter: e.chapter_index, sentence: e.sentence_index } });
            window.location.hash = '#/reader';
          }
        }],
      ];
      items.forEach(([label, fn]) => {
        const it = el('button', 'vocab-menu-item', label);
        it.onclick = () => { ov.remove(); fn(); };
        box.appendChild(it);
      });
      ov.appendChild(box);
      ov.addEventListener('click', (ev) => { if (ev.target === ov) ov.remove(); });
      if (window.AiduOverlayHost) window.AiduOverlayHost.mount(ov, 'popover');
      else document.body.appendChild(ov);
      if (row) row.classList.add('menu-open');
    }

    /** K29 (2026-08-14): 生词发音——走本地 TTS 常驻守护(与正文朗读同一引擎), 不是
     *  浏览器系统机械音。合成是异步 IPC(可能要等守护冷启动), 全程 toast 反馈
     *  (契约: ui:no-silent-action, 点了不能没反应)。 */
    _playPronunciation(word) {
      AiduToast.show('正在合成发音…', 'info');
      const play = (b64) => {
        const audio = new Audio('data:audio/wav;base64,' + b64);
        audio.play().catch((e) => AiduToast.show('播放失败: ' + e.message, 'error'));
      };
      // K32 (2026-08-15): 优先读本地预生成缓存, 命中直接播放; 未命中(null)降级到现场合成(原 K29 路径)。
      AiduDictionaryService.vocabReadCachedAudio(word).then((r) => {
        if (r.ok && r.data) { play(r.data); return; }
        AiduDictionaryService.ttsSynthWord(word).then((r2) => {
          if (!r2.ok) { AiduToast.show('发音失败: ' + r2.error, 'error'); return; }
          play(r2.data);
        });
      });
    }

    /** H5 (2026-08-11): 词频批量剔除 —— dry-run 先给数字, 用户确认后执行 */
    _removeCommonWords() {
      const topN = 3000;
      AiduDictionaryService.vocabCommonPreview(this.profileId, topN).then((res) => {
        if (!res.ok) { AiduToast.show('读取失败: ' + res.error, 'error'); return; }
        const d = res.data || {};
        if (!d.count) {
          AiduToast.show('没有命中最常见 ' + d.top_n + ' 词的条目', 'info');
          return;
        }
        const samples = (d.lemmas || []).slice(0, 8).join(' · ');
        AiduModal.confirm({
          title: `剔除最常见 ${d.top_n} 词?`,
          message: `将移出 ${d.count} 条最常见的词 (如 ${samples}${(d.lemmas || []).length > 8 ? ' …' : ''})。\n\n执行前自动备份, 完成后告诉你备份位置。只影响当前档案 "${this.profileId}"。`,
          confirmText: '剔除 ' + d.count + ' 条',
          danger: true,
          onConfirm: () => AiduDictionaryService.vocabRemoveCommon(this.profileId, topN).then((r) => {
            if (!r.ok) { throw new Error(r.error); }
            const rm = r.data || {};
            AiduToast.show(`已剔除 ${rm.removed} 条最常见词`, 'success');
            if (rm.backup_path) {
              setTimeout(() => AiduToast.show('备份: ' + rm.backup_path, 'info'), 1200);
            }
            this._load();
            return;
          }),
        });
      });
    }

    /** H4 (2026-08-11): 存量打散 —— dry-run 先给数字 (今天 1291 → 摊成每天 ~40), 确认后执行 */
    _spreadBacklog() {
      const cap = 40;
      AiduDictionaryService.vocabBacklogPreview(this.profileId, cap).then((res) => {
        if (!res.ok) { AiduToast.show('读取失败: ' + res.error, 'error'); return; }
        const d = res.data || {};
        if (!d.backlog_count) {
          AiduToast.show('没有存量到期词, 无需打散', 'info');
          return;
        }
        const before = d.today_before;
        const after = d.today_after;
        const mins = Math.ceil(before * 15 / 60);
        const minsAfter = Math.ceil(after * 15 / 60);
        AiduModal.confirm({
          title: `打散 ${d.backlog_count} 个存量到期词?`,
          message: `今天到期 ${before} 词 (约 ${mins} 分钟)。打散后今天只留 ${after} 词 (约 ${minsAfter} 分钟), 其余按加入顺序摊到未来 ${d.days} 天。\n\n执行前自动备份, 完成后告诉你备份位置。`,
          confirmText: `打散 (今天 ${before} → ${after})`,
          danger: true,
          onConfirm: () => AiduDictionaryService.vocabBacklogSpread(this.profileId, cap).then((r) => {
            if (!r.ok) { throw new Error(r.error); }
            const s = r.data || {};
            AiduToast.show(`已打散 ${s.spread} 词到未来 ${s.days} 天`, 'success');
            if (s.backup_path) {
              setTimeout(() => AiduToast.show('备份: ' + s.backup_path, 'info'), 1200);
            }
            this._load();
            return;
          }),
        });
      });
    }

    _export() {
      const n = this.entries.length;
      const data = JSON.stringify(this.entries, null, 2);
      const blob = new Blob([data], { type: 'application/json' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = `aidulc-vocab-${this.profileId}.json`;
      a.click();
      URL.revokeObjectURL(url);
      AiduToast.show(`已导出 ${n} 个生词`, 'success');
    }

    /** K19 (2026-08-14): CSV 导出 —— Front/Back/Example 三列, Anki「文件→导入」原生识别。
     *  RFC4180 引号转义(含逗号/换行/引号的字段本身), 不依赖任何第三方 CSV 库。 */
    _exportCsv() {
      const q = (s) => '"' + String(s == null ? '' : s).replace(/"/g, '""') + '"';
      const rows = [['Front', 'Back', 'Example'].map(q).join(',')];
      this.entries.forEach((e) => {
        rows.push([e.word, e.meaning || '', e.context || ''].map(q).join(','));
      });
      const blob = new Blob(['﻿' + rows.join('\r\n')], { type: 'text/csv' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = `aidulc-vocab-${this.profileId}.csv`;
      a.click();
      URL.revokeObjectURL(url);
      AiduToast.show(`已导出 ${this.entries.length} 个生词为 CSV`, 'success');
    }

    /** K32 (2026-08-15): 存量补齐发音 —— 幂等, 已有缓存的词后端直接跳过。
     *
     *  2026-08-17 (用户反馈"我跑了一个补全发音但是任务没有"): 原来是在这里跑
     *  `for (const w of words) await ttsCacheWord(w)`, 没有任务、没有进度、没法取消,
     *  切走页面循环就断且断在哪不知道。改成起 Rust 侧后台任务, 进度在"处理中"页看,
     *  这里只负责发起 + 给一句去哪看的提示。 */
    async _backfillPronunciations() {
      const words = this.entries.map((e) => e.word);
      if (!words.length) { AiduToast.show('生词本为空, 无需补全', 'info'); return; }
      const r = await AiduDictionaryService.vocabAudioStart(words);
      if (!r.ok) { AiduToast.show('补全发音启动失败: ' + r.error, 'error'); return; }
      const p = r.data || {};
      if (p.running && p.done > 0) {
        AiduToast.show('补全发音已经在跑了, 去「处理中」看进度', 'info');
        return;
      }
      AiduToast.show(`已开始为 ${words.length} 个词补全发音, 去「处理中」看进度(可取消)`, 'success');
    }

    /** K27 (2026-08-14, 用户拍板"可勾选, 各是个独立边界, 可以全选"): 备份前选类别。
     *  之前固定导出 vocab/dictionary/highlights, 不含书签/阅读进度(边界不一致,
     *  见 ROADMAP)——现在五类都能导出, 由用户自己勾选要哪些, 默认全选。 */
    _backup() {
      const CATEGORIES = [
        ['vocab', '生词'], ['dictionaries', '词典'], ['highlights', '摘录'],
        ['bookmarks', '书签'], ['reading_state', '阅读进度'],
      ];
      const ov = el('div', 'modal-overlay');
      const box = el('div', 'modal-box');
      box.setAttribute('role', 'dialog');
      box.setAttribute('aria-modal', 'true');
      box.appendChild(el('h2', 'modal-title', '备份哪些内容?'));
      box.appendChild(el('p', 'modal-message', '各类别互相独立, 默认全选; 只想备份某几类就取消勾选其它的。'));
      const checks = CATEGORIES.map(([key, label]) => {
        const row = el('label', 'settings-row');
        const cb = el('input');
        cb.type = 'checkbox';
        cb.checked = true;
        cb.dataset.key = key;
        row.append(cb, el('span', null, label));
        box.appendChild(row);
        return cb;
      });
      const actions = el('div', 'modal-actions');
      const cancel = el('button', 'btn-small', '取消');
      cancel.onclick = () => ov.remove();
      const confirm = el('button', 'btn-small btn-primary', '备份');
      confirm.onclick = () => {
        const scope = checks.filter((c) => c.checked).map((c) => c.dataset.key);
        if (!scope.length) { AiduToast.show('至少选一类', 'error'); return; }
        ov.remove();
        AiduBridge.transfer.exportData(scope).then((r) => {
          if (!r.ok) { AiduToast.show('备份失败: ' + r.error, 'error'); return; }
          const blob = new Blob([JSON.stringify(r.data, null, 2)], { type: 'application/json' });
          const url = URL.createObjectURL(blob);
          const a = document.createElement('a');
          a.href = url;
          a.download = 'aidulc-aidu-data.json';
          a.click();
          URL.revokeObjectURL(url);
          AiduToast.show('已备份为 aidulc-aidu-data.json', 'success');
        });
      };
      actions.append(cancel, confirm);
      box.appendChild(actions);
      ov.appendChild(box);
      ov.addEventListener('click', (e) => { if (e.target === ov) ov.remove(); });
      if (window.AiduOverlayHost) window.AiduOverlayHost.mount(ov, 'popover');
      else document.body.appendChild(ov);
    }

    /** F27: 从 .aidu-data 恢复 (按 updatedAt 合并, 新的覆盖旧的) */
    _restore() {
      const input = document.createElement('input');
      input.type = 'file';
      input.accept = '.json,.aidu-data';
      input.onchange = () => {
        const file = input.files && input.files[0];
        if (!file) return;
        const reader = new FileReader();
        reader.onload = () => {
          let backup;
          try { backup = JSON.parse(reader.result); }
          catch (e) { AiduToast.show('备份文件不是有效的 JSON', 'error'); return; }
          AiduBridge.transfer.importData(backup).then((r) => {
            if (!r.ok) { AiduToast.show('恢复失败: ' + r.error, 'error'); return; }
            const d = r.data || {};
            const bits = [];
            if (d.imported_vocab) bits.push(d.imported_vocab + ' 个生词');
            if (d.imported_dictionary) bits.push(d.imported_dictionary + ' 条词典');
            if (d.imported_highlights) bits.push(d.imported_highlights + ' 条摘录');
            // S5 (2026-11-15): 有条目没导进来 (写库失败/格式无法解析) 必须说出来, 不能只报成功数
            const failedN = (d.failed_vocab || 0) + (d.failed_dictionary || 0);
            const doneText = '已恢复' + (bits.length ? ' ' + bits.join(' · ') : '');
            AiduToast.show(
              failedN ? doneText + ` · 另有 ${failedN} 条没能导入 (详见日志)` : doneText,
              failedN ? 'error' : 'success');
            this._load();
          });
        };
        reader.readAsText(file);
      };
      input.click();
    }
  }

  global.VocabView = VocabView;
})(window);
