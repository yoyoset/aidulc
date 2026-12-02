/**
 * components/dictionary_card_render.js —— 词典卡 DOM 渲染辅助
 * 从 dictionary_panel.js 拆出 (H-05): 将原 232 行 _render() 拆为独立单一职责渲染函数。
 */
(function (global) {
  'use strict';

  const SOURCE_LABEL = {
    local: '个人词典',
    base: '基础词典',
    llm: '本地模型',
    server_ai: '服务端 AI',
    online: '在线 AI',
  };

  const SOURCE_TITLE = {
    local: '你之前查过、已存入个人词典的释义',
    base: '基础词典（种子词典 + 查词积累），瞬时且不占显卡',
    llm: '本机模型生成的释义，偶尔可能有误',
    server_ai: '服务器代调在线 AI 生成的释义（已存入你的个人词典）',
    online: '在线 AI 生成的释义（尚未存入词典），偶尔可能有误',
  };

  function collapsibleSection(label, contentEl) {
    const wrap = document.createElement('div');
    wrap.className = 'dict-sec';
    const head = document.createElement('button');
    head.className = 'dict-sec-head';
    head.textContent = label;
    head.setAttribute('aria-expanded', 'true');
    const body = document.createElement('div');
    body.className = 'dict-sec-body';
    body.appendChild(contentEl);
    head.onclick = () => {
      const collapsed = body.classList.toggle('dict-sec-collapsed');
      head.setAttribute('aria-expanded', String(!collapsed));
      head.classList.toggle('dict-sec-closed', collapsed);
    };
    wrap.append(head, body);
    return wrap;
  }

  function renderHeader(d, onSpeak) {
    const wordRow = document.createElement('div');
    wordRow.className = 'dict-word';
    wordRow.textContent = d.word;
    if (d.source && SOURCE_LABEL[d.source]) {
      const src = document.createElement('span');
      src.className = 'dict-source dict-source-' + d.source;
      src.textContent = SOURCE_LABEL[d.source];
      src.title = SOURCE_TITLE[d.source] || '';
      wordRow.appendChild(src);
    }
    if (d.phonetic) {
      const ph = document.createElement('span');
      ph.className = 'dict-phonetic';
      ph.textContent = d.phonetic;
      wordRow.appendChild(ph);
    }
    const speak = document.createElement('button');
    speak.className = 'btn-small dict-speak';
    if (global.AiduIcons) speak.appendChild(global.AiduIcons.svg('speaker', { size: 16 }));
    else speak.textContent = '🔊';
    speak.setAttribute('aria-label', '发音');
    speak.title = '发音';
    if (!global.speechSynthesis) {
      speak.disabled = true;
      speak.title = '当前环境不支持语音朗读';
      speak.setAttribute('aria-label', '发音 (当前环境不支持)');
    } else {
      speak.onclick = () => onSpeak(d.word);
    }
    wordRow.appendChild(speak);
    return wordRow;
  }

  function renderDefinitions(d) {
    const out = [];
    const pos = document.createElement('div');
    pos.className = 'dict-pos';
    pos.textContent = d.pos || '—';
    out.push(pos);

    const meanings = document.createElement('ul');
    meanings.className = 'dict-meanings';
    (d.meanings || []).forEach((m) => {
      const li = document.createElement('li');
      li.textContent = m;
      meanings.appendChild(li);
    });
    out.push(collapsibleSection('释义', meanings));
    return out;
  }

  function renderContextExamples(d) {
    const out = [];
    if (d.examples && d.examples.length) {
      const ex = document.createElement('div');
      ex.className = 'dict-examples';
      ex.textContent = d.examples[0];
      if (d.example_zh && d.example_zh[0]) {
        const zh = document.createElement('div');
        zh.className = 'dict-example-zh';
        zh.textContent = d.example_zh[0];
        ex.appendChild(zh);
      }
      out.push(collapsibleSection('例句', ex));
    }
    if (d.usage) {
      const usage = document.createElement('div');
      usage.className = 'dict-usage';
      usage.textContent = d.usage;
      out.push(collapsibleSection('用法', usage));
    }
    if (d.phrases && d.phrases.length) {
      const ph = document.createElement('div');
      ph.className = 'dict-phrases';
      ph.textContent = d.phrases.join(' · ');
      out.push(collapsibleSection('搭配', ph));
    }
    return out;
  }

  function renderActions(d, handlers) {
    const out = [];
    const serverMode = !(typeof AiduRuntimeModules !== 'undefined'
      && AiduRuntimeModules.getCapabilities
      && AiduRuntimeModules.getCapabilities()
      && AiduRuntimeModules.getCapabilities().runtime === 'desktop');
    const enrichLabel = serverMode ? '让 AI 结合这句话再讲一次' : '用本地 AI 再查一次';
    const enrichBtn = document.createElement('button');
    enrichBtn.className = 'btn-small';
    enrichBtn.textContent = enrichLabel;
    enrichBtn.title = serverMode
      ? '把这句话一起发给服务端 AI，重新生成更贴语境的释义/例句/用法'
      : '结合当前这句话, 用本地模型重新生成一次释义/例句/用法(比如换了新模型之后)';
    enrichBtn.onclick = () => handlers.onEnrich(enrichBtn, enrichLabel);
    out.push(enrichBtn);

    if (d.source === 'online') {
      const saveBtn = document.createElement('button');
      saveBtn.className = 'btn-small';
      saveBtn.textContent = '存入我的词典';
      saveBtn.title = '把这次在线模型的结果存进你自己的词典缓存(不影响其他人/其他档案看到的默认答案)';
      saveBtn.onclick = () => handlers.onSaveOnline(saveBtn);
      out.push(saveBtn);
    }

    const src = document.createElement('div');
    src.className = 'dict-source';
    src.textContent = d.source === 'llm'
      ? '以上为本词详情: 释义/例句/用法/搭配 (不是查询历史)。已存入本地词典, 不会自动加入生词本。'
      : d.source === 'server_ai'
      ? '以上为本词详情: 释义/例句/用法/搭配 (不是查询历史)。来源: 服务器代调的在线 AI, 已存入你的个人词典, 下次查同一个词会直接命中。'
      : d.source === 'base'
      ? '以上为本词详情 (不是查询历史)。来源: 基础词典(种子词典 + 查词积累)。'
      : d.source === 'online'
      ? '以上为本词详情 (不是查询历史)。来源: 在线 AI, 尚未存入词典——点上面「存入我的词典」才会留下。'
      : '以上为本词详情: 释义/例句/用法/搭配 (不是查询历史)。来源: 个人词典(你之前查过并保存的)。';
    out.push(src);

    const addBtn = document.createElement('button');
    addBtn.className = 'btn-primary';
    addBtn.textContent = d.in_vocab ? '✓ 已在生词本' : '+ 加入生词本';
    addBtn.disabled = !!d.in_vocab;
    addBtn.onclick = () => handlers.onAddVocab(addBtn);
    out.push(addBtn);
    return out;
  }

  global.AiduDictCardRender = {
    renderHeader,
    renderDefinitions,
    renderContextExamples,
    renderActions,
  };
})(window);
