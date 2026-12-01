/**
 * views/reader/reader_shortcuts.js —— 阅读器全局键盘事件分发 (H-07)
 */
(function (global) {
  'use strict';

  function onSpace(view) {
    if (!view._chapterHasAudio()) {
      view._toggleTts();
      return;
    }
    if (view.rd.pace === 'sentence' && view._followTarget >= 0) {
      view._playOne(view._followTarget);
    } else {
      view._togglePlayback();
    }
  }

  function onEnter(view) {
    if (view.rd.displayMode === 'guess') {
      view._toggleReveal(view._anchorIndex);
    } else if (view.rd.displayMode === 'bench' && view.supportPanel) {
      view.supportPanel.openTranslation();
    }
  }

  function onEscape(view) {
    if (view.chapterMenu && view.chapterMenu.isOpen()) { view.chapterMenu.close(); return; }
    if (view.silentCard && view.silentCard.isOpen()) { view.silentCard.hide(); return; }
    if (view.settingsOverlay && view.settingsOverlay.isOpen()) { view.settingsOverlay.close(); return; }
    if (view.commandPalette && view.commandPalette.isOpen()) { view.commandPalette.close(); return; }
    if (view.supportPanel && view.supportPanel.isTranslationOpen()) {
      view.supportPanel._toggleTranslation();
    }
  }

  function handleKeydown(view, e) {
    if (e.ctrlKey && (e.key === 'k' || e.key === 'K')) {
      e.preventDefault();
      if (view.chapterMenu) view.chapterMenu.closeExternal();
      if (view.commandPalette) view.commandPalette.toggle();
      return;
    }
    const t = e.target;
    if (t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.tagName === 'SELECT' || t.isContentEditable)) {
      return;
    }
    switch (e.key) {
      case 'j': case 'J': view._stepAnchor(1); e.preventDefault(); break;
      case 'k': case 'K': view._stepAnchor(-1); e.preventDefault(); break;
      case ' ': onSpace(view); e.preventDefault(); break;
      case 'Enter': onEnter(view); e.preventDefault(); break;
      case 't': case 'T': view._toggleSilentCard(); break;
      case 'Escape': onEscape(view); break;
      case 's': case 'S': view._togglePace(); e.preventDefault(); break;
      case '1': view._setMode('guess'); break;
      case '2': view._setMode('silent'); break;
      case '3': view._setMode('bench'); break;
      default: break;
    }
  }

  global.AiduReaderShortcuts = { handleKeydown, onSpace, onEnter, onEscape };
})(window);
