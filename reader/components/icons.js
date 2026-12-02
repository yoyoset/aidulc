/**
 * components/icons.js —— 全站统一线性矢量图标库 (24x24, 纸书精读语汇)
 *
 * 替代阅读器与工具栏中零散的系统 Emoji (🔖📕🔍📊🌙⚙⏱🎧▶等),
 * 全部使用 currentColor 描边 + 轻度透明纸感填充, 自动适配明暗主题与 5 套色系。
 */
(function (global) {
  'use strict';

  const SVG_NS = 'http://www.w3.org/2000/svg';

  const PATHS = {
    // 品牌 Logo (翻开的书 + 书签 + 声波)
    logo:
      '<path d="M4 6.5A2.5 2.5 0 0 1 6.5 4H10a3 3 0 0 1 2 2.8V19a2.5 2.5 0 0 0-2-1H6.5A2.5 2.5 0 0 1 4 15.5z" fill="currentColor" fill-opacity="0.16"/>' +
      '<path d="M20 6.5A2.5 2.5 0 0 0 17.5 4H14a3 3 0 0 0-2 2.8V19a2.5 2.5 0 0 1 2-1h3.5a2.5 2.5 0 0 0 2.5-2.5z" fill="currentColor" fill-opacity="0.08"/>' +
      '<path d="M4 6.5A2.5 2.5 0 0 1 6.5 4H10a3 3 0 0 1 2 2.8V19a2.5 2.5 0 0 0-2-1H6.5A2.5 2.5 0 0 1 4 15.5zM20 6.5A2.5 2.5 0 0 0 17.5 4H14a3 3 0 0 0-2 2.8V19a2.5 2.5 0 0 1 2-1h3.5a2.5 2.5 0 0 0 2.5-2.5z"/>' +
      '<path d="M15 4v5.5l1.5-1.1L18 9.5V4" fill="currentColor" fill-opacity="0.35"/>' +
      '<path d="M7.2 9h2.6M7.2 12.2h2.2"/>',

    // 书签 (空心 / 实心)
    bookmark:
      '<path d="M6.5 4.8A1.8 1.8 0 0 1 8.3 3h7.4a1.8 1.8 0 0 1 1.8 1.8V20.5L12 16.6l-5.5 3.9z" fill="currentColor" fill-opacity="0.1"/>' +
      '<path d="M6.5 4.8A1.8 1.8 0 0 1 8.3 3h7.4a1.8 1.8 0 0 1 1.8 1.8V20.5L12 16.6l-5.5 3.9z"/>',
    'bookmark-filled':
      '<path d="M6.5 4.8A1.8 1.8 0 0 1 8.3 3h7.4a1.8 1.8 0 0 1 1.8 1.8V20.5L12 16.6l-5.5 3.9z" fill="currentColor"/>',

    // 阅读 / 精读 (翻开的书页)
    read:
      '<path d="M3.5 6.2A2.2 2.2 0 0 1 5.7 4H10a2.8 2.8 0 0 1 2 2.6V19.5a2.6 2.6 0 0 0-2-1H5.7a2.2 2.2 0 0 1-2.2-2.2z" fill="currentColor" fill-opacity="0.1"/>' +
      '<path d="M3.5 6.2A2.2 2.2 0 0 1 5.7 4H10a2.8 2.8 0 0 1 2 2.6V19.5a2.6 2.6 0 0 0-2-1H5.7a2.2 2.2 0 0 1-2.2-2.2z"/>' +
      '<path d="M20.5 6.2A2.2 2.2 0 0 0 18.3 4H14a2.8 2.8 0 0 0-2 2.6V19.5a2.6 2.6 0 0 1 2-1h4.3a2.2 2.2 0 0 0 2.2-2.2z"/>' +
      '<path d="M6.8 8.8h2.6M6.8 12h2.2M14.6 8.8h2.6M14.6 12h2.2"/>',

    // 笔记 / 摘录本
    notes:
      '<path d="M6 4.5A1.5 1.5 0 0 1 7.5 3h8.8L19 5.8V19.5A1.5 1.5 0 0 1 17.5 21h-10A1.5 1.5 0 0 1 6 19.5z" fill="currentColor" fill-opacity="0.1"/>' +
      '<path d="M6 4.5A1.5 1.5 0 0 1 7.5 3h8.5L19 6v13.5a1.5 1.5 0 0 1-1.5 1.5h-10A1.5 1.5 0 0 1 6 19.5z"/>' +
      '<path d="M15.5 3v3.5H19M9.5 10.5h5.5M9.5 14h4"/>' +
      '<path d="M4.2 8h1.8M4.2 12h1.8M4.2 16h1.8"/>',

    // 放大镜 (搜索)
    search:
      '<circle cx="10.8" cy="10.8" r="6.6" fill="currentColor" fill-opacity="0.1"/>' +
      '<circle cx="10.8" cy="10.8" r="6.6"/>' +
      '<path d="M15.8 15.8L20.5 20.5"/>' +
      '<path d="M8.5 8.5a3.3 3.3 0 0 1 4.6 0" opacity="0.55"/>',

    // 先答后核 (思索卡 + 核对勾)
    'mode-guess':
      '<rect x="3.5" y="4" width="17" height="16" rx="3" fill="currentColor" fill-opacity="0.1"/>' +
      '<rect x="3.5" y="4" width="17" height="16" rx="3"/>' +
      '<path d="M7.5 9.2h4.2M7.5 13h2.8"/>' +
      '<path d="M13 13.8l2 2 3.2-3.8"/>',

    // 静默正文 (纯净排版页)
    'mode-silent':
      '<rect x="4" y="3.5" width="16" height="17" rx="2.5" fill="currentColor" fill-opacity="0.08"/>' +
      '<rect x="4" y="3.5" width="16" height="17" rx="2.5"/>' +
      '<path d="M7.8 8.5h8.4M7.8 12h8.4M7.8 15.5h5.2"/>',

    // 对照台 (双栏对照)
    'mode-bench':
      '<rect x="3.5" y="4" width="17" height="16" rx="2.5" fill="currentColor" fill-opacity="0.08"/>' +
      '<rect x="3.5" y="4" width="17" height="16" rx="2.5"/>' +
      '<path d="M12.5 4v16M6.8 9h2.8M6.8 12.5h2.8M6.8 16h2M15.2 9h2.4M15.2 12.5h2.4"/>',

    // 统计图表
    stats:
      '<rect x="4.5" y="13" width="3.4" height="6.5" rx="1" fill="currentColor" fill-opacity="0.16"/>' +
      '<rect x="10.3" y="8.5" width="3.4" height="11" rx="1" fill="currentColor" fill-opacity="0.22"/>' +
      '<rect x="16.1" y="5" width="3.4" height="14.5" rx="1" fill="currentColor" fill-opacity="0.14"/>' +
      '<rect x="4.5" y="13" width="3.4" height="6.5" rx="1"/>' +
      '<rect x="10.3" y="8.5" width="3.4" height="11" rx="1"/>' +
      '<rect x="16.1" y="5" width="3.4" height="14.5" rx="1"/>',

    // 连播与睡眠定时
    moon:
      '<path d="M19.2 14.4A7.6 7.6 0 0 1 9.6 4.8a7.8 7.8 0 1 0 9.6 9.6z" fill="currentColor" fill-opacity="0.14"/>' +
      '<path d="M19.2 14.4A7.6 7.6 0 0 1 9.6 4.8a7.8 7.8 0 1 0 9.6 9.6z"/>' +
      '<path d="M17.5 5.2v2.2M16.4 6.3h2.2"/>',

    // 页面设置 (滑块)
    settings:
      '<path d="M4 7h6M14 7h6M4 12h10M18 12h2M4 17h3M11 17h9"/>' +
      '<circle cx="12" cy="7" r="2" fill="currentColor" fill-opacity="0.16"/>' +
      '<circle cx="16" cy="12" r="2" fill="currentColor" fill-opacity="0.16"/>' +
      '<circle cx="9" cy="17" r="2" fill="currentColor" fill-opacity="0.16"/>' +
      '<circle cx="12" cy="7" r="2"/><circle cx="16" cy="12" r="2"/><circle cx="9" cy="17" r="2"/>',

    // 跟读校准 (秒表)
    sync:
      '<circle cx="12" cy="13.2" r="7" fill="currentColor" fill-opacity="0.1"/>' +
      '<circle cx="12" cy="13.2" r="7"/>' +
      '<path d="M9.5 3.5h5M12 3.5v2.7M12 13.2l2.8-2.4M17.4 7.8l1.3-1.3"/>',

    // 返回
    back:
      '<path d="M15 5.5L8.5 12 15 18.5"/>',

    // 章节目录
    chapters:
      '<path d="M4.5 7h2M9.5 7h10M4.5 12h2M9.5 12h10M4.5 17h2M9.5 17h7.5"/>',

    // 下拉箭头
    'chevron-down':
      '<path d="M6.5 9.5L12 15l5.5-5.5"/>',

    // 播放 / 暂停 / 停止
    play:
      '<path d="M7.5 5.5l11 6.5-11 6.5z" fill="currentColor" fill-opacity="0.22"/>' +
      '<path d="M7.5 5.5l11 6.5-11 6.5z"/>',
    pause:
      '<rect x="6.5" y="5.5" width="3.6" height="13" rx="1" fill="currentColor" fill-opacity="0.22"/>' +
      '<rect x="13.9" y="5.5" width="3.6" height="13" rx="1" fill="currentColor" fill-opacity="0.22"/>' +
      '<rect x="6.5" y="5.5" width="3.6" height="13" rx="1"/>' +
      '<rect x="13.9" y="5.5" width="3.6" height="13" rx="1"/>',
    stop:
      '<rect x="6" y="6" width="12" height="12" rx="2" fill="currentColor" fill-opacity="0.22"/>' +
      '<rect x="6" y="6" width="12" height="12" rx="2"/>',

    // 跟读循环
    follow:
      '<path d="M4.5 11.5A6.5 6.5 0 0 1 15.8 7l1.7 1.7"/>' +
      '<path d="M17.5 4.8v3.9h-3.9"/>' +
      '<path d="M19.5 12.5A6.5 6.5 0 0 1 8.2 17l-1.7-1.7"/>' +
      '<path d="M6.5 19.2v-3.9h3.9"/>',

    // 译文解说
    translate:
      '<path d="M4.5 6.5h9M9 4.5v2M6.2 6.5c.6 3 2.4 5.4 5.2 7.2M11.6 6.5c-.9 2.9-3.1 5.5-6.6 7.3"/>' +
      '<path d="M13.5 19l3-8 3 8M14.5 16.5h4"/>',

    // 听书耳机
    headphones:
      '<path d="M4.5 14v-1.5a7.5 7.5 0 0 1 15 0V14"/>' +
      '<rect x="3.5" y="13.5" width="3.6" height="6" rx="1.6" fill="currentColor" fill-opacity="0.18"/>' +
      '<rect x="16.9" y="13.5" width="3.6" height="6" rx="1.6" fill="currentColor" fill-opacity="0.18"/>' +
      '<rect x="3.5" y="13.5" width="3.6" height="6" rx="1.6"/>' +
      '<rect x="16.9" y="13.5" width="3.6" height="6" rx="1.6"/>',

    // 录音麦克风
    mic:
      '<rect x="8.8" y="3.8" width="6.4" height="10" rx="3.2" fill="currentColor" fill-opacity="0.16"/>' +
      '<rect x="8.8" y="3.8" width="6.4" height="10" rx="3.2"/>' +
      '<path d="M6 11.5a6 6 0 0 0 12 0M12 17.5v3M9 20.5h6"/>',

    // 发音喇叭
    speaker:
      '<path d="M4.5 9.5h3.8l4.7-4v13l-4.7-4H4.5z" fill="currentColor" fill-opacity="0.16"/>' +
      '<path d="M4.5 9.5h3.8l4.7-4v13l-4.7-4H4.5z"/>' +
      '<path d="M16.2 9.2a4.2 4.2 0 0 1 0 5.6M18.6 6.8a7.4 7.4 0 0 1 0 10.4"/>',

    // AI 精析星芒
    sparkle:
      '<path d="M12 3.5l1.9 5.6L19.5 11l-5.6 1.9L12 18.5l-1.9-5.6L4.5 11l5.6-1.9z" fill="currentColor" fill-opacity="0.18"/>' +
      '<path d="M12 3.5l1.9 5.6L19.5 11l-5.6 1.9L12 18.5l-1.9-5.6L4.5 11l5.6-1.9z"/>' +
      '<path d="M18.5 4.2v2.4M17.3 5.4h2.4"/>',

    // 上一章 / 下一章
    'prev-track':
      '<path d="M6.5 6v12"/>' +
      '<path d="M17.5 6.5L9.5 12l8 5.5z" fill="currentColor" fill-opacity="0.18"/>' +
      '<path d="M17.5 6.5L9.5 12l8 5.5z"/>',
    'next-track':
      '<path d="M17.5 6v12"/>' +
      '<path d="M6.5 6.5L14.5 12l-8 5.5z" fill="currentColor" fill-opacity="0.18"/>' +
      '<path d="M6.5 6.5L14.5 12l-8 5.5z"/>',

    // 删除 / 重点记 / 太熟了 / 关闭
    trash:
      '<path d="M4.5 7h15M9.5 4h5M7 7l.9 12.2a1.5 1.5 0 0 0 1.5 1.3h5.2a1.5 1.5 0 0 0 1.5-1.3L17 7M10.2 11v5.5M13.8 11v5.5"/>',
    heart:
      '<path d="M12 19.6l-6.6-6.2a4.4 4.4 0 0 1 6.2-6.2l.4.4.4-.4a4.4 4.4 0 0 1 6.2 6.2z" fill="currentColor" fill-opacity="0.16"/>' +
      '<path d="M12 19.6l-6.6-6.2a4.4 4.4 0 0 1 6.2-6.2l.4.4.4-.4a4.4 4.4 0 0 1 6.2 6.2z"/>',
    'thumb-down':
      '<path d="M15.5 4.5H8a2 2 0 0 0-1.9 1.4l-1.7 5.3a1.8 1.8 0 0 0 1.7 2.3H10l-.6 3.7a1.5 1.5 0 0 0 2.7 1.1l3.4-5.3V4.5z" fill="currentColor" fill-opacity="0.12"/>' +
      '<path d="M15.5 4.5H8a2 2 0 0 0-1.9 1.4l-1.7 5.3a1.8 1.8 0 0 0 1.7 2.3H10l-.6 3.7a1.5 1.5 0 0 0 2.7 1.1l3.4-5.3V4.5zM15.5 4.5h3a1.5 1.5 0 0 1 1.5 1.5v5.5a1.5 1.5 0 0 1-1.5 1.5h-3"/>',
    close:
      '<path d="M6.5 6.5l11 11M17.5 6.5l-11 11"/>',
  };

  function svg(name, opts) {
    const o = opts || {};
    const size = o.size || 20;
    const cls = 'aidu-icon' + (o.className ? ' ' + o.className : '');
    if (typeof document === 'undefined' || !document.createElementNS) {
      const fallback = typeof document !== 'undefined' ? document.createElement('span') : { className: cls };
      fallback.className = cls;
      return fallback;
    }
    const el = document.createElementNS(SVG_NS, 'svg');
    el.setAttribute('viewBox', '0 0 24 24');
    el.setAttribute('width', String(size));
    el.setAttribute('height', String(size));
    el.setAttribute('fill', 'none');
    el.setAttribute('stroke', 'currentColor');
    el.setAttribute('stroke-width', String(o.strokeWidth || 1.8));
    el.setAttribute('stroke-linecap', 'round');
    el.setAttribute('stroke-linejoin', 'round');
    el.setAttribute('aria-hidden', 'true');
    el.setAttribute('class', cls);
    el.innerHTML = PATHS[name] || '';
    return el;
  }

  function setButton(btn, name, label, opts) {
    if (!btn) return btn;
    btn.innerHTML = '';
    if (name) btn.appendChild(svg(name, opts));
    if (label != null && label !== '') {
      const span = document.createElement('span');
      span.className = (opts && opts.labelClass) || 'aidu-btn-label';
      span.textContent = label;
      btn.appendChild(span);
    }
    return btn;
  }

  global.AiduIcons = {
    svg,
    setButton,
    has: (name) => Object.prototype.hasOwnProperty.call(PATHS, name),
    names: () => Object.keys(PATHS),
  };
})(typeof window !== 'undefined' ? window : globalThis);
