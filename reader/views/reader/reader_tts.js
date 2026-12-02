/**
 * views/reader/reader_tts.js —— 无音频短文 Web Speech API 朗读状态机 (H-07)
 */
(function (global) {
  'use strict';

  function stop(view) {
    view._ttsGen = (view._ttsGen || 0) + 1;
    const wasOn = !!view._ttsOn;
    view._ttsOn = false;
    const synth = global.speechSynthesis;
    if (synth) {
      try { synth.cancel(); } catch (_) { /* 忽略 */ }
    }
    if (wasOn && view._onPlayingChange) view._onPlayingChange(false);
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
    const gen = (view._ttsGen = (view._ttsGen || 0) + 1);
    view._ttsOn = true;
    const lang = (view.bookpack && view.bookpack.sourceLanguage) || 'en';
    const start = Math.max(0, view._anchorIndex);
    const speakAt = (i) => {
      if (gen !== view._ttsGen || !view._ttsOn) return;
      if (i >= view.sentences.length) {
        view._ttsOn = false;
        if (view._onPlayingChange) view._onPlayingChange(false);
        view._setStatus('本章朗读完毕');
        return;
      }
      const text = view.sentences[i] && view.sentences[i].original_text;
      if (!text) { speakAt(i + 1); return; }
      view._onReadingAnchor(i);
      view._trackShadow(i);
      const u = new global.SpeechSynthesisUtterance(text);
      u.lang = lang === 'en' ? 'en-US' : lang;
      u.rate = view._speed || 1;
      u.onend = () => {
        if (gen !== view._ttsGen || !view._ttsOn) return;
        speakAt(i + 1);
      };
      u.onerror = () => {
        if (gen !== view._ttsGen || !view._ttsOn) return;
        view._ttsOn = false;
        if (view._onPlayingChange) view._onPlayingChange(false);
      };
      synth.speak(u);
    };
    synth.cancel();
    if (view._onPlayingChange) view._onPlayingChange(true);
    view._setStatus('系统 TTS 朗读中 (本章无预合成音频)');
    speakAt(start);
  }

  global.AiduReaderTts = { toggle, stop };
})(window);
