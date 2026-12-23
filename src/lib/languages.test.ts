import { describe, expect, it } from 'vitest';
import { languageForPath, loadLanguage } from './languages';

describe('editor language support', () => {
  it.each([
    ['sample.cpp', 'cpp'],
    ['sample.rs', 'rust'],
    ['sample.py', 'python'],
    ['sample.js', 'javascript'],
    ['Cargo.toml', 'toml'],
  ])('loads CodeMirror support for %s', async (path, language) => {
    expect(languageForPath(path).id).toBe(language);
    expect(await loadLanguage(path)).not.toBeNull();
  });
});
