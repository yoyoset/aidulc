/**
 * night_listen_view.test.js —— 息屏听书播放状态同步与音频加载期兜底测试
 */
import { describe, it, expect, beforeAll, afterEach } from 'vitest';

function makeEl(tag) {
  const classes = new Set();
  const attrs = new Map();
  const el = {
    tagName: String(tag || 'div').toUpperCase(),
    className: '',
    textContent: '',
    innerHTML: '',
    children: [],
    parentNode: null,
    style: {
      removeProperty(k) { delete this[k]; },
    },
    classList: {
      add: (...cs) => cs.forEach((c) => classes.add(c)),
      remove: (...cs) => cs.forEach((c) => classes.delete(c)),
      toggle: (c, f) => {
        if (f === undefined) {
          if (classes.has(c)) { classes.delete(c); return false; }
          classes.add(c); return true;
        }
        if (f) classes.add(c); else classes.delete(c);
        return !!f;
      },
      contains: (c) => classes.has(c),
    },
    setAttribute: (k, v) => attrs.set(k, String(v)),
    getAttribute: (k) => attrs.get(k) || null,
    appendChild(child) {
      if (child.parentNode) child.parentNode.children = child.parentNode.children.filter((c) => c !== child);
      child.parentNode = el;
      el.children.push(child);
      return child;
    },
    append(...nodes) {
      nodes.forEach((n) => el.appendChild(n));
    },
    removeChild(child) {
      el.children = el.children.filter((c) => c !== child);
      child.parentNode = null;
      return child;
    },
  };
  return el;
}

function makeFakeAudio({ paused = true, duration = 120, currentTime = 0 } = {}) {
  const listeners = new Map();
  const audio = {
    paused,
    duration,
    currentTime,
    addEventListener(type, fn) {
      if (!listeners.has(type)) listeners.set(type, new Set());
      listeners.get(type).add(fn);
    },
    removeEventListener(type, fn) {
      if (listeners.has(type)) listeners.get(type).delete(fn);
    },
    emit(type) {
      const set = listeners.get(type);
      if (set) set.forEach((fn) => fn());
    },
    play() {
      audio.paused = false;
      audio.emit('play');
      return Promise.resolve();
    },
    pause() {
      audio.paused = true;
      audio.emit('pause');
    },
  };
  return audio;
}

beforeAll(async () => {
  globalThis.window = globalThis;
  globalThis.document = {
    body: makeEl('body'),
    createElement: (tag) => makeEl(tag),
  };
  await import('../views/reader/night_listen_view.js');
  await import('../views/reader/reader_tts.js');
});

describe('AiduNightListenView', () => {
  let view = null;

  afterEach(() => {
    if (view) { view.close(); view = null; }
  });

  it('切章后 sync() 重新绑定新 audio 并刷新章名与播放图标', () => {
    const audio1 = makeFakeAudio({ paused: false });
    const audio2 = makeFakeAudio({ paused: true });
    let curAudio = audio1;
    let chIdx = 0;

    view = new globalThis.AiduNightListenView({
      getAudio: () => curAudio,
      hasAudio: () => true,
      getBook: () => ({ title: 'Test Book', chapters: [{ title: 'Ch1' }, { title: 'Ch2' }] }),
      getChapterIndex: () => chIdx,
    });
    view.open();
    expect(view._playBtn.textContent).toBe('⏸');
    expect(view._chapterEl.textContent).toContain('Ch1');

    // 切到第 2 章, 新 audio 就绪并自动开始播放
    chIdx = 1;
    curAudio = audio2;
    view.sync();
    expect(view._chapterEl.textContent).toContain('Ch2');
    expect(view._playBtn.textContent).toBe('▶');

    audio2.play();
    expect(view._playBtn.textContent).toBe('⏸');
    audio2.pause();
    expect(view._playBtn.textContent).toBe('▶');
  });

  it('章节有音频但尚未加载完成时点击播放, 不报错"没有预合成音频", 就绪后自动播放', async () => {
    let curAudio = null;
    let resolveReady;
    const readyPromise = new Promise((r) => { resolveReady = r; });

    view = new globalThis.AiduNightListenView({
      getAudio: () => curAudio,
      whenAudioReady: () => readyPromise,
      hasAudio: () => true,
      getBook: () => ({ title: 'Book', chapters: [{ title: 'Ch1' }] }),
      getChapterIndex: () => 0,
    });
    view.open();
    view._toggle();

    expect(view._sleepEl.textContent).toContain('音频加载中');
    expect(view._sleepEl.textContent).not.toContain('不支持系统朗读');

    const audio = makeFakeAudio({ paused: true });
    curAudio = audio;
    resolveReady();
    await readyPromise;
    await Promise.resolve();

    expect(audio.paused).toBe(false);
    expect(view._playBtn.textContent).toBe('⏸');
  });

  it('切到无音频章时进度条与时间归零并清除 _pendingAutoPlay', () => {
    let curAudio = makeFakeAudio({ paused: true, duration: 120, currentTime: 45 });
    let hasAud = true;
    let chIdx = 0;

    view = new globalThis.AiduNightListenView({
      getAudio: () => curAudio,
      hasAudio: () => hasAud,
      getBook: () => ({ title: 'Book', chapters: [{ title: 'Ch1' }, { title: 'Ch2' }] }),
      getChapterIndex: () => chIdx,
    });
    view.open();
    expect(view._fill.style.width).toBe('37.5%');
    expect(view._curEl.textContent).toBe('0:45');
    expect(view._durEl.textContent).toBe('2:00');

    view._pendingAutoPlay = true;
    chIdx = 1;
    curAudio = null;
    hasAud = false;
    view.sync();

    expect(view._fill.style.width).toBe('0%');
    expect(view._curEl.textContent).toBe('0:00');
    expect(view._durEl.textContent).toBe('0:00');
    expect(view._pendingAutoPlay).toBe(false);
  });

  it('加载期提示不被 _paintSleep() 冲掉, 加载失败 resolve 时复位 _pendingAutoPlay', async () => {
    let resolveReady;
    const readyPromise = new Promise((r) => { resolveReady = r; });

    view = new globalThis.AiduNightListenView({
      getAudio: () => null,
      whenAudioReady: () => readyPromise,
      hasAudio: () => true,
      getBook: () => ({ title: 'Book', chapters: [{ title: 'Ch1' }] }),
      getChapterIndex: () => 0,
    });
    view.open();
    view._toggle();
    expect(view._pendingAutoPlay).toBe(true);
    expect(view._sleepEl.textContent).toContain('音频加载中');

    view._paintSleep();
    expect(view._sleepEl.textContent).toContain('音频加载中');

    resolveReady();
    await readyPromise;
    await Promise.resolve();
    expect(view._pendingAutoPlay).toBe(false);
    expect(view._sleepEl.textContent).toBe('睡眠定时: 关');
  });

  it('外部同层 modal 互斥关闭时触发 onForceClose 且彻底清理定时器与监听', async () => {
    const overlayRoot = makeEl('div');
    const appMain = makeEl('main');
    const origGetById = globalThis.document.getElementById;
    const origDocEl = globalThis.document.documentElement;
    globalThis.document.getElementById = (id) => {
      if (id === 'overlay-root') return overlayRoot;
      if (id === 'app-main') return appMain;
      return null;
    };
    globalThis.document.documentElement = makeEl('html');
    await import('../core/overlay_manager.js');
    await import('../core/overlay_host.js');

    let forced = 0;
    const audio = makeFakeAudio({ paused: true });
    try {
      view = new globalThis.AiduNightListenView({
        getAudio: () => audio,
        hasAudio: () => true,
        getBook: () => ({ title: 'Book', chapters: [{ title: 'Ch1' }] }),
        getChapterIndex: () => 0,
        onForceClose: () => { forced++; },
      });
      view.open();
      expect(view._timer).not.toBeNull();
      expect(view._boundAudio).toBe(audio);

      globalThis.AiduOverlayHost.mount(makeEl('div'), 'modal');
      expect(forced).toBe(1);
      expect(view._timer).toBeNull();
      expect(view._boundAudio).toBeNull();
      expect(view.el).toBeNull();
    } finally {
      globalThis.AiduOverlayHost.manager().closeAll();
      delete globalThis.AiduOverlayHost;
      delete globalThis.AiduOverlay;
      globalThis.document.getElementById = origGetById;
      globalThis.document.documentElement = origDocEl;
    }
  });

  it('夜间听书播放优先走 deps.onPlayAudio', () => {
    const audio = makeFakeAudio({ paused: true });
    let called = 0;
    view = new globalThis.AiduNightListenView({
      getAudio: () => audio,
      hasAudio: () => true,
      getBook: () => ({ title: 'Book', chapters: [{ title: 'Ch1' }] }),
      getChapterIndex: () => 0,
      onPlayAudio: () => {
        called++;
        return audio.play();
      },
    });
    view.open();
    view._toggle();
    expect(called).toBe(1);
    expect(audio.paused).toBe(false);
  });

  it('无音频章开启 TTS 后切章自动停止朗读, 睡眠定时到点自动停播, 且旧 utterance 异步 onerror 不误杀新朗读', () => {
    const origSynth = globalThis.speechSynthesis;
    const origUtter = globalThis.SpeechSynthesisUtterance;
    const utterances = [];
    let cancels = 0;
    globalThis.SpeechSynthesisUtterance = class {
      constructor(text) { this.text = text; }
    };
    globalThis.speechSynthesis = {
      cancel: () => { cancels++; },
      speak: (u) => { utterances.push(u); },
    };

    try {
      let chIdx = 0;
      let tickAction = null;
      view = new globalThis.AiduNightListenView({
        getAudio: () => null,
        hasAudio: () => false,
        getBook: () => ({ title: 'Book', chapters: [{ title: 'Ch1' }, { title: 'Ch2' }] }),
        getChapterIndex: () => chIdx,
        getSentences: () => [{ original_text: 'Sentence one.' }, { original_text: 'Sentence two.' }],
        onSleepTick: () => tickAction,
      });
      view.open();
      view._toggle();
      expect(view._ttsOn).toBe(true);
      expect(utterances.length).toBe(1);
      const firstU = utterances[0];

      // 切章后 sync() 应停掉 TTS
      chIdx = 1;
      const cancelBefore = cancels;
      view.sync();
      expect(view._ttsOn).toBe(false);
      expect(cancels).toBeGreaterThan(cancelBefore);

      // 重新开启 TTS，模拟旧 utterance 异步派发 onerror 不误杀当前朗读
      view._toggle();
      expect(view._ttsOn).toBe(true);
      firstU.onerror();
      expect(view._ttsOn).toBe(true);

      // 睡眠定时到点停播
      tickAction = { action: 'stop' };
      utterances[utterances.length - 1].onend();
      expect(view._ttsOn).toBe(false);
    } finally {
      globalThis.speechSynthesis = origSynth;
      globalThis.SpeechSynthesisUtterance = origUtter;
    }
  });
});

describe('AiduReaderTts', () => {
  it('开始和停止系统朗读时通知 _onPlayingChange', () => {
    const events = [];
    const origSynth = globalThis.speechSynthesis;
    const origUtter = globalThis.SpeechSynthesisUtterance;
    globalThis.SpeechSynthesisUtterance = class {
      constructor(text) { this.text = text; }
    };
    globalThis.speechSynthesis = {
      cancel: () => {},
      speak: () => {},
    };

    try {
      const view = {
        _ttsOn: false,
        _anchorIndex: 0,
        sentences: [{ original_text: 'Hello world.' }],
        bookpack: { sourceLanguage: 'en' },
        _onPlayingChange: (p) => events.push(p),
        _setStatus: () => {},
        _onReadingAnchor: () => {},
        _trackShadow: () => {},
      };

      globalThis.AiduReaderTts.toggle(view);
      expect(view._ttsOn).toBe(true);
      expect(events).toEqual([true]);

      globalThis.AiduReaderTts.stop(view);
      expect(view._ttsOn).toBe(false);
      expect(events).toEqual([true, false]);
    } finally {
      globalThis.speechSynthesis = origSynth;
      globalThis.SpeechSynthesisUtterance = origUtter;
    }
  });

  it('旧 utterance 在 cancel() 后异步触发 onerror 不误杀新启动的朗读', () => {
    const origSynth = globalThis.speechSynthesis;
    const origUtter = globalThis.SpeechSynthesisUtterance;
    const utterances = [];
    const events = [];
    globalThis.SpeechSynthesisUtterance = class {
      constructor(text) { this.text = text; }
    };
    globalThis.speechSynthesis = {
      cancel: () => {},
      speak: (u) => { utterances.push(u); },
    };

    try {
      const view = {
        _ttsOn: false,
        _anchorIndex: 0,
        sentences: [{ original_text: 'First sentence.' }],
        bookpack: { sourceLanguage: 'en' },
        _onPlayingChange: (p) => events.push(p),
        _setStatus: () => {},
        _onReadingAnchor: () => {},
        _trackShadow: () => {},
      };

      globalThis.AiduReaderTts.toggle(view);
      const firstU = utterances[0];
      globalThis.AiduReaderTts.stop(view);
      globalThis.AiduReaderTts.toggle(view);
      expect(view._ttsOn).toBe(true);

      firstU.onerror();
      expect(view._ttsOn).toBe(true);
      expect(events).toEqual([true, false, true]);
    } finally {
      globalThis.speechSynthesis = origSynth;
      globalThis.SpeechSynthesisUtterance = origUtter;
    }
  });
});
