/**
 * views/admin/prep_hub_mgr.js —— 管理中枢「备料中心 (Prep Hub)」(docs/04 §3, docs/06 页面 6)
 *
 * 解决的是 2.0 的 D2: 算力在 Windows/Colab, Web 端却零入口、零状态。这里把
 * 三件事收在一页: 三大入库通道 / 在线节点心跳 / 制片密钥 + 最近入库流水。
 *
 * 数据只来自 `/api/v1/admin/prep/*` 与 SSE `prep-node-changed`; 不读桌面文件,
 * 也不在这里执行任何备料算力 (docs/07 NG2)。
 */
(function (global) {
  'use strict';

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  function api(path, options) {
    return global.AiduAuth && AiduAuth.request
      ? AiduAuth.request(path, options)
      : Promise.resolve({ ok: false, error: '没有可用的会话' });
  }

  class AdminPrepHubMgr {
    constructor() {
      this._timer = null;
      this._root = null;
      this._nodesEl = null;
      this._logsEl = null;
      this._keysEl = null;
      this._overview = null;
    }

    render(pane) {
      pane.innerHTML = '';
      const root = el('div', 'prep-hub');
      root.appendChild(el('div', 'settings-section-title', '备料中心'));
      root.appendChild(
        el('div', 'settings-hint', '算力在你自己的电脑/Colab 上跑；这里只负责入口、心跳与入库记录。')
      );
      root.appendChild(this._channels());
      const mid = el('div', 'prep-mid-grid');
      const nodesCard = el('section', 'prep-card');
      nodesCard.appendChild(el('div', 'settings-section-title', '在线备料节点'));
      this._nodesEl = el('div', 'prep-nodes');
      nodesCard.appendChild(this._nodesEl);
      const keysCard = el('section', 'prep-card');
      keysCard.appendChild(el('div', 'settings-section-title', '制片密钥 (Ingest Keys)'));
      this._keysEl = el('div', 'prep-keys');
      keysCard.appendChild(this._keysEl);
      mid.append(nodesCard, keysCard);
      root.appendChild(mid);

      root.appendChild(this._quickImport());
      this._logsEl = el('div', 'prep-logs');
      root.appendChild(el('div', 'settings-section-title', '最近入库流水'));
      root.appendChild(this._logsEl);
      pane.appendChild(root);
      this._root = root;
    }

    /** 分区可见: 拉一次 + 15s 轮询 */
    resume() {
      this._load();
      if (this._timer) clearInterval(this._timer);
      this._timer = setInterval(() => this._load(), 15000);
    }

    /** 分区不可见: 停轮询 (SSE 事件仍会在无定时器时触发一次刷新, 无害) */
    pause() {
      if (this._timer) clearInterval(this._timer);
      this._timer = null;
    }

    /** 通道 A/B/C: 本地一键唤起 / Colab / .bookpack.zip 直传 */
    _channels() {
      const wrap = el('div', 'prep-channels');

      const local = el('section', 'prep-channel');
      local.appendChild(el('div', 'prep-channel-title', 'Windows 本机 GPU 备料台'));
      const launch = el('button', 'btn-primary', '① 一键启动本机备料台');
      launch.type = 'button';
      launch.onclick = () => this._launchLocal(launch);
      local.appendChild(launch);
      local.appendChild(
        el('div', 'settings-hint', '若 3 秒内没有弹出窗口，说明本机还没安装/注册备料台。')
      );
      const copyServer = el('button', 'btn-small', '复制服务器地址');
      copyServer.type = 'button';
      copyServer.onclick = () => this._copy(window.location.origin);
      local.appendChild(copyServer);

      const colab = el('section', 'prep-channel');
      colab.appendChild(el('div', 'prep-channel-title', 'Colab 云端制片器'));
      const go = el('button', 'btn-primary', '② 打开 Colab Notebook');
      go.type = 'button';
      go.onclick = () => {
        const url = this._overview && this._overview.colab_url;
        if (url) window.open(url, '_blank', 'noopener');
        else if (global.AiduToast) AiduToast.show('服务器还没配置 Colab 地址 (AIDULC_COLAB_URL)', 'info');
      };
      colab.appendChild(go);
      const snippet = el('button', 'btn-small', '复制配置片段');
      snippet.type = 'button';
      snippet.onclick = () => this._copy(
        'SERVER_URL=' + window.location.origin + '\nINGEST_KEY=<在这里粘贴制片密钥>\n'
      );
      colab.appendChild(snippet);

      const zip = el('section', 'prep-channel');
      zip.appendChild(el('div', 'prep-channel-title', '成品 .bookpack.zip 直传'));
      const file = document.createElement('input');
      file.type = 'file';
      file.accept = '.zip,application/zip';
      file.style.display = 'none';
      const pick = el('button', 'btn-primary', '③ 选择 .zip 上传');
      pick.type = 'button';
      pick.onclick = () => file.click();
      file.onchange = () => {
        const f = file.files && file.files[0];
        file.value = '';
        if (f) this._uploadZip(f, pick);
      };
      zip.append(pick, file);

      wrap.append(local, colab, zip);
      return wrap;
    }

    /** 随手精读: 一段英文 → 标准单章书 (admin-only, docs/02 §4) */
    _quickImport() {
      const box = el('section', 'prep-quick');
      box.appendChild(el('div', 'settings-section-title', '随手精读 (粘贴短文)'));
      const title = document.createElement('input');
      title.type = 'text';
      title.className = 'prep-quick-title';
      title.placeholder = '标题 (如: The Little Prince · 第一章)';
      const text = document.createElement('textarea');
      text.className = 'prep-quick-text';
      text.rows = 6;
      text.placeholder = '粘贴一篇英文短文 / 新闻 / 段落…';
      const btn = el('button', 'btn-primary', '导入为短文 (复用阅读器)');
      btn.type = 'button';
      btn.onclick = () => {
        const raw = text.value.trim();
        if (!raw) {
          if (global.AiduToast) AiduToast.show('先粘贴正文', 'info');
          return;
        }
        btn.disabled = true;
        api('/api/v1/admin/articles/quick-import', {
          method: 'POST',
          body: {
            title: title.value.trim() || '随手精读',
            raw_text: raw,
            source_language: 'en',
            target_language: 'zh-CN',
            tags: ['短文'],
          },
        }).then((r) => {
          btn.disabled = false;
          if (!r.ok) {
            if (global.AiduToast) AiduToast.show('导入失败: ' + (r.error || ''), 'error');
            return;
          }
          const d = r.data || {};
          text.value = '';
          title.value = '';
          if (global.AiduToast) {
            AiduToast.show('已入库: ' + (d.sentence_count || 0) + ' 句, 在书库打开', 'success');
          }
          this._load();
        });
      };
      box.append(title, text, btn);
      box.appendChild(
        el('div', 'settings-hint', '短文没有预合成音频，阅读器会用浏览器系统朗读 (TTS)。')
      );
      return box;
    }

    _launchLocal(btn) {
      const old = btn.textContent;
      btn.textContent = '正在唤起…';
      const server = window.location.origin;
      // 安全红线: URI 只带 server, 绝不带 Ingest Key (docs/04 §3.3)
      window.location.href = 'aidulc-prep://open?server=' + encodeURIComponent(server);
      setTimeout(() => {
        btn.textContent = old;
        if (global.AiduToast) {
          AiduToast.show('没弹出? 点「复制服务器地址」按安装指引填到备料台', 'info');
        }
      }, 3000);
    }

    async _copy(text) {
      let copied = false;
      if (navigator.clipboard && navigator.clipboard.writeText) {
        try {
          await navigator.clipboard.writeText(text);
          copied = true;
        } catch (_) { copied = false; }
      }
      if (!copied && document && document.createElement) {
        const ta = document.createElement('textarea');
        ta.value = text;
        ta.style.position = 'fixed';
        ta.style.opacity = '0';
        document.body.appendChild(ta);
        ta.focus();
        ta.select();
        try { copied = !!document.execCommand('copy'); } catch (_) { copied = false; }
        ta.remove();
      }
      if (copied) {
        if (global.AiduToast) AiduToast.show('已复制', 'success');
        return true;
      }
      if (global.AiduToast) AiduToast.show('自动复制受限，请手动选中上方密钥复制', 'info');
      return false;
    }

    _uploadZip(file, btn) {
      if (!global.AiduAuth || !AiduAuth.token()) return;
      const fd = new FormData();
      fd.append('file', file);
      btn.disabled = true;
      btn.textContent = '上传中… 0%';
      const done = (text) => {
        btn.disabled = false;
        btn.textContent = text;
      };
      // 用 XHR 而不是 fetch: fetch 没有上传进度, 而 45MB 书包在手机网里"没反应"最劝退
      const xhr = new XMLHttpRequest();
      xhr.open('POST', '/api/v1/admin/books/import-zip');
      xhr.setRequestHeader('Authorization', 'Bearer ' + AiduAuth.token());
      xhr.upload.onprogress = (e) => {
        if (e.lengthComputable) {
          btn.textContent = '上传中… ' + Math.round((e.loaded / e.total) * 100) + '%';
        }
      };
      xhr.onload = () => {
        let p = null;
        try { p = JSON.parse(xhr.responseText); } catch (_) { p = null; }
        done('③ 选择 .zip 上传');
        if (!p || p.ok === false) {
          if (global.AiduToast) {
            AiduToast.show('上传失败: ' + ((p && (p.error || p.error_code)) || ('HTTP ' + xhr.status)), 'error');
          }
          return;
        }
        if (global.AiduToast) AiduToast.show('已入库: ' + ((p.data && p.data.title) || file.name), 'success');
        this._load();
      };
      xhr.onerror = () => {
        done('③ 选择 .zip 上传');
        if (global.AiduToast) AiduToast.show('上传失败: 网络中断', 'error');
      };
      xhr.send(fd);
    }

    _load() {
      api('/api/v1/admin/prep/overview').then((r) => {
        if (!r.ok) {
          if (this._nodesEl) this._nodesEl.textContent = '加载失败: ' + (r.error || '');
          return;
        }
        this._overview = r.data || {};
        this._paintNodes(this._overview.nodes || []);
        this._paintKeys(this._overview.active_ingest_keys_count || 0);
        this._paintLogs(this._overview.recent_logs || []);
      });
      this._loadKeys();
    }

    _paintNodes(nodes) {
      if (!this._nodesEl) return;
      this._nodesEl.innerHTML = '';
      if (!nodes.length) {
        this._nodesEl.appendChild(el('div', 'settings-hint', '还没有节点发过心跳。'));
        return;
      }
      nodes.forEach((n) => {
        const row = el('div', 'prep-node prep-node-' + (n.status || 'offline'));
        const dot = el('span', 'prep-dot');
        const title = el('span', 'prep-node-name', n.name || n.node_id);
        const detail = el('span', 'prep-node-detail');
        if (n.status === 'busy') {
          detail.textContent = (n.current_stage || '处理中') + ' · ' + (n.current_job_title || '') + ' · ' + (n.progress_pct || 0) + '%';
        } else if (n.status === 'idle') {
          detail.textContent = '在线待命';
        } else {
          detail.textContent = '离线 (超过 60 秒无心跳)';
        }
        row.append(dot, title, detail);
        this._nodesEl.appendChild(row);
      });
    }

    _paintLogs(logs) {
      if (!this._logsEl) return;
      this._logsEl.innerHTML = '';
      if (!logs.length) {
        this._logsEl.appendChild(el('div', 'settings-hint', '还没有入库记录。'));
        return;
      }
      const table = el('table', 'prep-logs-table');
      const thead = el('thead');
      const hr = el('tr');
      ['时间', '来源', '书籍名称', '语言', '状态'].forEach((h) => hr.appendChild(el('th', null, h)));
      thead.appendChild(hr);
      const tbody = el('tbody');
      logs.slice(0, 20).forEach((l) => {
        const tr = el('tr');
        const when = l.created_at ? new Date(l.created_at).toLocaleString() : '—';
        const src = l.source === 'web_upload' ? '网页直传' : l.source === 'colab_push' ? 'Colab 云端' : 'Windows 本机';
        tr.appendChild(el('td', 'prep-log-time', when));
        tr.appendChild(el('td', 'prep-log-src', src));
        tr.appendChild(el('td', 'prep-log-title', l.book_title || l.origin_id || '—'));
        tr.appendChild(el('td', null, String(l.lang || 'EN').toUpperCase()));
        const stTd = el('td');
        const badge = el('span', 'prep-log-badge ' + (l.status === 'failed' ? 'is-failed' : 'is-ok'),
          l.status === 'failed' ? '失败' : '成功');
        stTd.appendChild(badge);
        tr.appendChild(stTd);
        tbody.appendChild(tr);
      });
      table.append(thead, tbody);
      this._logsEl.appendChild(table);
    }

    _paintKeys(activeCount) {
      if (!this._keysEl) return;
      const head = this._keysEl.querySelector('.prep-keys-head');
      if (head) head.textContent = '有效密钥: ' + activeCount;
    }

    _loadKeys() {
      api('/api/v1/admin/ingest-keys').then((r) => {
        if (!this._keysEl) return;
        this._keysEl.innerHTML = '';
        const head = el('div', 'prep-keys-head settings-hint', '加载中…');
        this._keysEl.appendChild(head);
        const create = el('button', 'btn-small btn-primary', '新建制片密钥');
        create.type = 'button';
        create.onclick = () => {
          create.disabled = true;
          api('/api/v1/admin/ingest-keys', { method: 'POST', body: { label: '备料台' } }).then((cr) => {
            create.disabled = false;
            if (!cr.ok) {
              if (global.AiduToast) AiduToast.show('签发失败: ' + (cr.error || ''), 'error');
              return;
            }
            const d = cr.data || {};
            // 明文只出现这一次: 用 prompt 卡片展示, 用户可复制
            if (global.AiduModal) {
              const box = document.createElement('div');
              const p = document.createElement('p');
              p.textContent = '这是唯一一次显示明文密钥，请立刻复制到备料台：';
              const code = document.createElement('code');
              code.className = 'prep-key-plain';
              code.textContent = d.token || '';
              box.append(p, code);
              AiduModal.confirm({
                title: '制片密钥已创建',
                message: '',
                body: box,
                confirmText: '复制并关闭',
                cancelText: '直接关闭',
                onConfirm: () => this._copy(d.token || '').then((ok) => ok),
              });
            }
            this._load();
          });
        };
        this._keysEl.appendChild(create);
        const keys = (r.ok && r.data && r.data.keys) || [];
        if (!keys.length) {
          this._keysEl.appendChild(el('div', 'settings-hint', '还没有制片密钥。'));
          return;
        }
        keys.forEach((k) => {
          const row = el('div', 'prep-key');
          row.appendChild(el('span', 'prep-key-name', k.name || k.id));
          row.appendChild(el('span', 'settings-hint', k.revoked ? '已吊销' : (k.last_used_at ? '最近使用 ' + new Date(k.last_used_at).toLocaleString() : '从未使用')));
          if (!k.revoked) {
            const del = el('button', 'btn-small btn-danger', '吊销');
            del.type = 'button';
            del.onclick = () => {
              const doRevoke = async () => {
                del.disabled = true;
                try {
                  const rr = await api('/api/v1/admin/ingest-keys/' + encodeURIComponent(k.id), { method: 'DELETE' });
                  if (!rr || !rr.ok) {
                    del.disabled = false;
                    if (global.AiduToast) AiduToast.show('吊销失败: ' + ((rr && rr.error) || ''), 'error');
                    return false;
                  }
                  if (global.AiduToast) AiduToast.show('已吊销密钥', 'info');
                  this._load();
                } catch (e) {
                  del.disabled = false;
                  if (global.AiduToast) AiduToast.show('吊销失败: ' + ((e && e.message) || e), 'error');
                  return false;
                }
              };
              if (global.AiduModal && AiduModal.confirm) {
                AiduModal.confirm({
                  title: '吊销制片密钥',
                  message: '确定吊销「' + (k.name || k.id) + '」？吊销后使用该密钥的备料台将立即失效。',
                  confirmText: '吊销',
                  danger: true,
                  onConfirm: doRevoke,
                });
              } else {
                doRevoke();
              }
            };
            row.appendChild(del);
          }
          this._keysEl.appendChild(row);
        });
      });
    }

    cleanup() {
      if (this._timer) clearInterval(this._timer);
      this._timer = null;
      this._root = null;
    }
  }

  global.AdminPrepHubMgr = AdminPrepHubMgr;
})(window);
