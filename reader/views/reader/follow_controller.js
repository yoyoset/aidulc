/**
 * views/reader/follow_controller.js —— 逐句跟读控制器
 *
 * 从 reader_view.js 拆出：管理逐句/通篇节奏切换、预设档位、微调参数、节拍点与盲跟属性。
 */
(function (global) {
  'use strict';

  class FollowController {
    constructor(view) {
      this.view = view;
    }

    toggleFollow(index) {
      const v = this.view;
      if (v.rd.pace === 'sentence' && v._followTarget === index) {
        this.exitSentencePace();
        return;
      }
      this.enterSentencePace({ index, play: true });
    }

    enterSentencePace(opts = {}) {
      const v = this.view;
      const target = opts.index != null ? opts.index : v._anchorIndex;
      v.rd.setPace('sentence');
      if (v._followTarget >= 0 && v._followTarget !== target && v.renderer) {
        v.renderer.setBlockFollow(v._followTarget, false);
      }
      v._followTarget = target;
      this.updatePaceUI();
      this.updateFollowDataAttrs();
      v._persistSettings();
      if (v.renderer) v.renderer.setBlockFollow(target, true);
      v._setAnchor(target, { scroll: true, center: 0.42 });
      const preset = global.AiduFollowPresets ? AiduFollowPresets.presetByKey(v._presetKey) : null;
      if (v.followBar) v.followBar.setBeats(1, preset ? preset.repeat : 1);
      if (opts.play) v._playOne(target);
      if (v.actionBar && v.actionBar.index === target) v._syncActionBar(target);
    }

    exitSentencePace() {
      const v = this.view;
      v.rd.setPace('flow');
      this.updatePaceUI();
      this.updateFollowDataAttrs();
      v._persistSettings();
      if (v.renderer && v._followTarget >= 0) {
        v.renderer.setBlockFollow(v._followTarget, false);
      }
      const prev = v._followTarget;
      v._followTarget = -1;
      if (v.actionBar && v.actionBar.index === prev) v._syncActionBar(prev);
    }

    togglePace() {
      const v = this.view;
      if (v.rd.pace === 'flow') this.enterSentencePace({ index: v._anchorIndex, play: false });
      else this.exitSentencePace();
    }

    selectPreset(key) {
      const v = this.view;
      const p = global.AiduFollowPresets ? AiduFollowPresets.presetByKey(key) : null;
      if (!p) return;
      v._presetKey = key;
      if (v._settings) {
        v._settings.preset = key;
        v._settings.speed = p.speed;
      }
      v.shadow.setRepeat(p.repeat);
      v.shadow.setGap(p.gapMs);
      v.shadow.setSpeed(p.speed);
      v._speed = p.speed;
      v.player.speed = p.speed;
      if (v.player.audio) v.player.audio.playbackRate = p.speed;
      v._blind = p.blind;
      if (v.followBar) {
        v.followBar.setPreset(p);
        v.followBar.setBeats(1, p.repeat);
      }
      this.updateFollowDataAttrs();
      v._persistSettings();
    }

    onFineTune(patch) {
      const v = this.view;
      if ('repeat' in patch) v.shadow.setRepeat(patch.repeat);
      if ('gapMs' in patch) v.shadow.setGap(patch.gapMs);
      if ('speed' in patch) this.setSpeed(patch.speed);
    }

    setSpeed(speedVal) {
      const v = this.view;
      v._speed = Math.min(2, Math.max(0.5, speedVal));
      v.shadow.setSpeed(v._speed);
      v.player.speed = v._speed;
      if (v.player.audio) v.player.audio.playbackRate = v._speed;
      v._persistSettings();
    }

    onShadowAction(action) {
      const v = this.view;
      if (!v.followBar) return;
      const preset = global.AiduFollowPresets ? AiduFollowPresets.presetByKey(v._presetKey) : null;
      const total = preset ? preset.repeat : 1;
      if (action.type === 'next') {
        v.followBar.setBeats(1, total);
      } else if (action.type === 'repeat') {
        const pass = Math.max(1, total - v.shadow.repeatLeft + 1);
        v.followBar.setBeats(pass, total);
      }
    }

    trackShadow(index) {
      const v = this.view;
      if (!v._shadowDone) v._shadowDone = new Set();
      v._shadowDone.add(index);
      const c = v.renderer && v.renderer._blockCache.get(index);
      if (c && c.block) c.block.classList.add('shadowed');
      v._scheduleSave();
    }

    updatePaceUI() {
      const v = this.view;
      if (v.followBar) v.followBar.el.classList.toggle('visible', v.rd.pace === 'sentence');
      const content = document.getElementById('reader-content');
      if (content) content.dataset.pace = v.rd.pace;
      if (v.settingsOverlay && v.settingsOverlay.setPace) v.settingsOverlay.setPace(v.rd.pace);
    }

    updateFollowDataAttrs() {
      const v = this.view;
      const content = document.getElementById('reader-content');
      if (!content) return;
      content.dataset.pace = v.rd.pace;
      content.dataset.blind = (v._blind && v._granularity === 'word') ? '1' : '0';
      if (v.renderer && v.renderer._blockCache) {
        v.renderer._blockCache.forEach((c) => {
          if (c && c.ab && c.ab.setPace) c.ab.setPace(v.rd.pace);
        });
      }
    }
  }

  global.AiduFollowController = FollowController;
})(typeof window !== 'undefined' ? window : globalThis);
