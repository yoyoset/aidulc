/**
 * atomic_block.js —— 单句块构建 (S5 三模式阅读器重写, 2026-08-08)
 *
 * 保留 (aidu 语义原样继承): 分词 / 短语动词联动 / 智能空格 / 点词查词 / 双击书签。
 * 拆分 (H-08): 将原 369 行 create() 拆为职责清晰的辅助函数，单函数 ≤ 80 行。
 */
(function (global) {
  'use strict';

  const t = (key) => ({ 'reader.play': '播放', 'deep.phrasalVerb': '短语动词' }[key] || '');
  const STICKY_PRE = ['(', '[', '{', '“', '‘'];
  const STICKY_POST = ['.', ',', '!', '?', ':', ';', ')', ']', '}', '”', '’', "'", '’'];

  function buildBlockTools(block, sentence, index, handlers) {
    const { onPlay, onFollowToggle, onRevealToggle, onFailureInfo } = handlers;
    const tools = document.createElement('div');
    tools.className = 'tools';
    const mkTool = (cls, text, title, onClick) => {
      const btn = document.createElement('button');
      btn.className = 'atool ' + cls;
      btn.title = title;
      btn.setAttribute('aria-label', title);
      btn.textContent = text;
      btn.onclick = (e) => { e.stopPropagation(); onClick && onClick(); };
      tools.appendChild(btn);
      return btn;
    };
    const playBtn = mkTool('atool-play', '▶', '从这句播到章末', () => onPlay && onPlay(index));
    const followBtn = mkTool('atool-follow', '↻', '逐句跟读 (进/退)', () => onFollowToggle && onFollowToggle(index));
    const revealBtn = document.createElement('button');
    revealBtn.className = 'atool atool-reveal';
    revealBtn.title = '核对 / 收起';
    revealBtn.textContent = '↧';
    revealBtn.onclick = (e) => { e.stopPropagation(); onRevealToggle && onRevealToggle(index); };
    tools.appendChild(revealBtn);

    const health = global.AiduSentenceHealth;
    const issues = health ? health.issuesOf(sentence) : [];
    if (issues.length) {
      block.classList.add('blk-failed');
      mkTool('atool-warn', '!', '这句有环节没处理成功: ' + health.describe(issues),
        () => onFailureInfo && onFailureInfo(index, issues));
    }
    block.appendChild(tools);
    return { playBtn, followBtn, revealBtn };
  }

  function buildPhrasalMap(sentence) {
    const indexToPv = new Map();
    if (sentence.phrasal_verbs) {
      sentence.phrasal_verbs.forEach((pv) => {
        (pv.indices || []).forEach((idx) => indexToPv.set(idx, pv));
        pv.correctedIndices = pv.indices;
      });
    }
    return indexToPv;
  }

  function bindTokenInteractions(block, tok, seg, segIdx, indexToPv, sentence, onBubbleClick) {
    tok.onmouseenter = () => {
      const pv = indexToPv.get(segIdx);
      if (!pv) return;
      block.querySelectorAll('.bubble').forEach((b) => {
        if (b.dataset.pvId === pv.lemma) b.classList.add('linked-hover');
      });
    };
    tok.onmouseleave = () => {
      block.querySelectorAll('.linked-hover').forEach((b) => b.classList.remove('linked-hover'));
    };
    tok.onclick = (e) => {
      e.stopPropagation();
      const pv = indexToPv.get(segIdx);
      let finalSeg = seg;
      block.querySelectorAll('.linked-highlight').forEach((b) => b.classList.remove('linked-highlight'));
      if (pv) {
        block.querySelectorAll('.bubble').forEach((b) => {
          const targetIdx = parseInt(b.dataset.segIdx, 10);
          if (pv.correctedIndices.includes(targetIdx)) b.classList.add('linked-highlight');
        });
        finalSeg = [pv.text, 'VERB', pv.lemma];
      }
      onBubbleClick(tok, finalSeg, sentence.original_text);
    };
  }

  function renderTokensWithVocabHint(block, textContainer, sentence, options, onBubbleClick) {
    const { savedSet, learningSet } = options;
    const indexToPv = buildPhrasalMap(sentence);
    if (!sentence.segments || !Array.isArray(sentence.segments) || !sentence.segments.length) {
      textContainer.textContent = sentence.original_text;
      return;
    }
    sentence.segments.forEach((seg, segIdx) => {
      const [word, pos, lemma] = Array.isArray(seg) ? seg : [seg.word || seg.w, seg.pos || seg.p, seg.lemma || seg.l];
      const tok = document.createElement('span');
      tok.textContent = word || '';
      tok.className = 'bubble tok';
      tok.dataset.segIdx = segIdx;
      const linkedPv = indexToPv.get(segIdx);
      if (linkedPv || !['STOP', 'NUM', 'PUNCT'].includes(pos)) {
        tok.classList.add('interactive');
        if (lemma) tok.dataset.lemma = lemma.toLowerCase();
        if (savedSet.has(lemma?.toLowerCase()) || savedSet.has((word || '').toLowerCase())) tok.classList.add('saved');
        if (learningSet && global.AiduVocabHighlight) {
          if (global.AiduVocabHighlight.classify(lemma || word, learningSet, lemma) === global.AiduVocabHighlight.LEVEL_LEARNING) {
            tok.classList.add('vocab-mark');
          }
        }
        if (linkedPv) {
          tok.classList.add('phrasal-member');
          tok.title = `${t('deep.phrasalVerb')}: ${linkedPv.lemma}`;
        }
        bindTokenInteractions(block, tok, seg, segIdx, indexToPv, sentence, onBubbleClick);
      }
      textContainer.appendChild(tok);
      appendSmartSpace(textContainer, sentence.segments, segIdx, word, tok, linkedPv, indexToPv);
    });
  }

  function appendSmartSpace(textContainer, segments, segIdx, word, tok, linkedPv, indexToPv) {
    if (segIdx >= segments.length - 1) return;
    const nextSeg = segments[segIdx + 1];
    const nextWord = Array.isArray(nextSeg) ? nextSeg[0] : (nextSeg.word || nextSeg.w || '');
    if (STICKY_PRE.includes(word) || STICKY_POST.includes(nextWord)) return;
    const spaceSpan = document.createElement('span');
    spaceSpan.textContent = ' ';
    const nextLinkedPv = indexToPv.get(segIdx + 1);
    if (linkedPv && nextLinkedPv && linkedPv.lemma === nextLinkedPv.lemma) {
      spaceSpan.className = 'phrasal-space';
      spaceSpan.dataset.pvId = linkedPv.lemma;
      tok.dataset.pvId = linkedPv.lemma;
    }
    textContainer.appendChild(spaceSpan);
  }

  function renderSupportBlock(sentence) {
    const support = document.createElement('div');
    support.className = 'support';
    const scar = document.createElement('div');
    scar.className = 'scar';
    scar.title = '已核对过 · Enter 再看';
    support.appendChild(scar);
    const supportBody = document.createElement('div');
    supportBody.className = 'support-body';
    if (sentence.translation) {
      const tr = document.createElement('div');
      tr.className = 'translation-row';
      const span = document.createElement('span');
      span.className = 'text';
      span.textContent = sentence.translation;
      tr.appendChild(span);
      supportBody.appendChild(tr);
    }
    if (sentence.explanation) {
      const ex = document.createElement('div');
      ex.className = 'explanation-row';
      const span = document.createElement('span');
      span.className = 'text';
      span.textContent = sentence.explanation;
      ex.appendChild(span);
      supportBody.appendChild(ex);
    }
    support.appendChild(supportBody);
    return support;
  }

  function attachBlockApi(block, els) {
    const { playBtn, followBtn, revealBtn, rowEn, sweep, hint } = els;
    let supportState = 'hidden';
    let isPlaying = false;
    let isFollow = false;
    let blockPace = 'flow';
    return {
      el: block,
      isRevealed: () => supportState === 'revealed',
      setCurrent: () => { block.classList.add('current'); hint.textContent = ''; },
      unsetCurrent: () => block.classList.remove('current'),
      showSupport(state) {
        supportState = state;
        block.classList.remove('support-hidden', 'support-revealed', 'support-scar');
        block.classList.add(state === 'revealed' ? 'support-revealed' : state === 'scar' ? 'support-scar' : 'support-hidden');
        revealBtn.textContent = state === 'revealed' ? '↥' : '↧';
        revealBtn.title = state === 'revealed' ? '收起' : state === 'scar' ? '已核对过 · Enter 再看' : '核对';
      },
      setHint: (text) => { hint.textContent = text || ''; hint.classList.toggle('visible', !!text && supportState !== 'revealed'); },
      setPlaying(v) {
        isPlaying = !!v;
        playBtn.textContent = isPlaying ? '❙❙' : '▶';
        playBtn.title = isPlaying ? '暂停这句' : (blockPace === 'sentence' ? '只播这句 (逐句)' : '从这句播到章末');
        playBtn.setAttribute('aria-label', playBtn.title);
        playBtn.classList.toggle('active', isPlaying);
      },
      setPace(p) {
        blockPace = p === 'sentence' ? 'sentence' : 'flow';
        playBtn.title = isPlaying ? '暂停这句' : (blockPace === 'sentence' ? '只播这句 (逐句)' : '从这句播到章末');
        playBtn.setAttribute('aria-label', playBtn.title);
      },
      setFollow(v) {
        isFollow = !!v;
        followBtn.classList.toggle('active', isFollow);
        followBtn.textContent = isFollow ? '⤫' : '↻';
        followBtn.title = isFollow ? '退出逐句跟读' : '逐句跟读 (进/退)';
        followBtn.setAttribute('aria-label', followBtn.title);
      },
      _bubble: (segIdx) => (segIdx >= 0 ? block.querySelector(`.bubble[data-seg-idx="${segIdx}"]`) : null),
      _clearWordReadingInner() {
        const cur = block.querySelector('.bubble.word-reading');
        if (cur) cur.classList.remove('word-reading');
      },
      setWordReading(segIdx) {
        this._clearWordReadingInner();
        const b = this._bubble(segIdx);
        if (b) b.classList.add('word-reading');
      },
      clearWordReading() {
        this._clearWordReadingInner();
      },
      measureSweep() {
        const blockRect = block.getBoundingClientRect();
        const rowRect = rowEn.getBoundingClientRect();
        this._sweepWords = [];
        rowEn.querySelectorAll('.bubble[data-seg-idx]').forEach((b) => {
          const idx = parseInt(b.dataset.segIdx, 10);
          if (!Number.isNaN(idx)) this._sweepWords[idx] = { left: b.offsetLeft || 0, width: b.offsetWidth || 0 };
        });
        sweep.style.display = 'block';
        sweep.style.width = '1px';
        sweep.style.top = (rowRect.bottom - blockRect.top + 2) + 'px';
        sweep.style.transform = 'translate3d(0px,0,0) scaleX(0)';
        return true;
      },
      setSweep(segIdx) {
        const m = this._sweepWords && this._sweepWords[segIdx];
        sweep.style.transform = m ? `translate3d(${m.left}px,0,0) scaleX(${Math.max(1, m.width)})` : 'translate3d(0px,0,0) scaleX(0)';
      },
      setSweepVisible: (v) => { sweep.style.display = v ? 'block' : 'none'; },
      getSweepEl: () => sweep,
    };
  }

  class AtomicBlock {
    static create(sentence, index, handlers, options = {}) {
      const {
        mode = 'guess', current = false, savedSet = new Set(),
        learningSet = null, bookmarkIndices = new Set(), verifiedSet = new Set(), highlights = [],
      } = options;
      if (!sentence || typeof sentence.original_text === 'undefined') {
        const err = document.createElement('div');
        err.className = 'atomic-block blk';
        err.innerHTML = `<b style="color:var(--md-sys-color-error)">[Data Error: Block ${index} is missing content]</b>`;
        return err;
      }
      const block = document.createElement('div');
      block.className = 'atomic-block blk';
      block.dataset.index = index;
      if (bookmarkIndices.has(index)) block.classList.add('bookmark-active');
      const hlList = (highlights || []).filter((h) => h.sentence_index === index);
      if (hlList.length) block.classList.add('highlighted');

      block.onclick = (e) => {
        if (!e.target.closest('button') && !e.target.closest('.bubble') && handlers.onSelect) handlers.onSelect(index);
      };
      block.ondblclick = (e) => {
        if (handlers.onBookmark) { e.preventDefault(); handlers.onBookmark(index); }
      };

      const { playBtn, followBtn, revealBtn } = buildBlockTools(block, sentence, index, handlers);
      const rowEn = document.createElement('div');
      rowEn.className = 'row-en sentence';
      const textContainer = document.createElement('div');
      textContainer.style.flex = '1';
      renderTokensWithVocabHint(block, textContainer, sentence, { savedSet, learningSet }, handlers.onBubbleClick);
      rowEn.appendChild(textContainer);
      block.appendChild(rowEn);

      hlList.forEach((h) => {
        if (h.start_seg == null || h.end_seg == null) return;
        for (let i = h.start_seg; i <= h.end_seg; i++) {
          const tokEl = textContainer.querySelector(`.bubble[data-seg-idx="${i}"]`);
          if (tokEl) tokEl.classList.add('hl-span');
        }
      });

      const sweep = document.createElement('div');
      sweep.className = 'sweep';
      const hint = document.createElement('div');
      hint.className = 'hint';
      block.append(sweep, hint, renderSupportBlock(sentence));

      const api = attachBlockApi(block, { playBtn, followBtn, revealBtn, rowEn, sweep, hint });
      block._ab = api;
      const initial = supportForMode(mode, current, verifiedSet.has(index));
      api.showSupport(initial.state);
      if (initial.hint) api.setHint(initial.hint);
      if (current) api.setCurrent();
      return block;
    }
  }

  function supportForMode(mode, current, verified) {
    if (mode === 'guess') {
      if (current) {
        return verified ? { state: 'scar', hint: '已核对过 · Enter 再看' } : { state: 'hidden', hint: '先自己讲一遍 · Enter 核对' };
      }
      return { state: 'hidden', hint: '' };
    }
    if (mode === 'silent') return { state: 'hidden', hint: current ? 'T 调出支撑卡片' : '' };
    return { state: 'hidden', hint: '' };
  }

  global.AtomicBlock = AtomicBlock;
})(window);
