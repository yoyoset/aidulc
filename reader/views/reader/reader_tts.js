/**
 * views/reader/reader_tts.js —— 无音频短文 Web Speech API 朗读状态机 (H-07)
 */
(function (global) {
  'use strict';

  function stop(view) {
    view._ttsOn = false;
    const synth = global.speechSynthesis;
    if (synth) {
      try { synth.cancel(); } catch (_) { /* 忽略 */ }
    }
  }

  function toggle(view) {
    const synth = global.speechSynthesis;
    if (!synth) {
      view._setStatus('这台设备不支持系统朗读, 且本章没有预合成音频');
      return;
    }
    if (view._ttsOn) {
      stop(view);
      view._setStatus('已暂停系统朗读');
      return;
    }
    if (!view.sentences.length) return;
    view._ttsOn = true;
    const lang = (view.bookpack && view.bookpack.sourceLanguage) || 'en';
    const start = Math.max(0, view._anchorIndex);
    const speakAt = (i) => {
      if (!view._ttsOn || i >= view.sentences.length) {
        view._ttsOn = false;
        view._setStatus(i >= view.sentences.length ? '本章朗读完毕' : '');
        return;
      }
      const text = view.sentences[i] && view.sentences[i].original_text;
      if (!text) { speakAt(i + 1); return; }
      view._onReadingAnchor(i);
      view._trackShadow(i);
      const u = new global.SpeechSynthesisUtterance(text);
      u.lang = lang === 'en' ? 'en-US' : lang;
      u.rate = view._speed || 1;
      u.onend = () => speakAt(i + 1);
      u.onerror = () => { view._ttsOn = false; };
      synth.speak(u);
    };
    synth.cancel();
    view._setStatus('系统 TTS 朗读中 (本章无预合成音频)');
    speakAt(start);
  }

  global.AiduReaderTts = { toggle, stop };
})(window);
