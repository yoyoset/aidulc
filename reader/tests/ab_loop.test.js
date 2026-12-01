import { describe, it, expect, beforeAll } from 'vitest';
import { readFileSync } from 'fs';
import { fileURLToPath } from 'url';
import { dirname, join } from 'path';

const __dirname = dirname(fileURLToPath(import.meta.url));
const root = join(__dirname, '..');

beforeAll(() => {
  globalThis.window = globalThis;
  eval(readFileSync(join(root, 'core/ab_loop.js'), 'utf8'));
});

describe('AiduAbLoop (H-11)', () => {
  it('starts inactive with null bounds', () => {
    const st = globalThis.AiduAbLoop.create();
    expect(st).toEqual({ a: null, b: null, active: false });
    expect(globalThis.AiduAbLoop.label(st)).toBe('A-B');
    expect(globalThis.AiduAbLoop.nextTarget(st, 3)).toBeNull();
  });

  it('sets A then B and activates loop', () => {
    let st = globalThis.AiduAbLoop.create();
    st = globalThis.AiduAbLoop.setA(st, 2);
    expect(st).toEqual({ a: 2, b: null, active: false });
    expect(globalThis.AiduAbLoop.label(st)).toBe('A:3…');
    st = globalThis.AiduAbLoop.setB(st, 5);
    expect(st).toEqual({ a: 2, b: 5, active: true });
    expect(globalThis.AiduAbLoop.label(st)).toBe('A-B:3-6');
  });

  it('swaps bounds if B < A and resets B if new A > B', () => {
    let st = globalThis.AiduAbLoop.setA(globalThis.AiduAbLoop.create(), 5);
    st = globalThis.AiduAbLoop.setB(st, 2);
    expect(st).toEqual({ a: 2, b: 5, active: true });
    st = globalThis.AiduAbLoop.setA(st, 6);
    expect(st).toEqual({ a: 6, b: null, active: false });
  });

  it('returns loop-back target when finishing at or past B', () => {
    let st = globalThis.AiduAbLoop.setA(globalThis.AiduAbLoop.create(), 1);
    st = globalThis.AiduAbLoop.setB(st, 3);
    expect(globalThis.AiduAbLoop.nextTarget(st, 1)).toBeNull();
    expect(globalThis.AiduAbLoop.nextTarget(st, 2)).toBeNull();
    expect(globalThis.AiduAbLoop.nextTarget(st, 3)).toBe(1);
    expect(globalThis.AiduAbLoop.nextTarget(st, 0)).toBe(1);
    st = globalThis.AiduAbLoop.clear();
    expect(globalThis.AiduAbLoop.nextTarget(st, 3)).toBeNull();
  });
});
