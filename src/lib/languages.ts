import type { Extension } from '@codemirror/state';

export interface LanguageInfo {
  id: string;
  label: string;
}

const byExtension: Record<string, LanguageInfo> = {
  c: { id: 'cpp', label: 'C' },
  h: { id: 'cpp', label: 'C' },
  cc: { id: 'cpp', label: 'C++' },
  cpp: { id: 'cpp', label: 'C++' },
  cxx: { id: 'cpp', label: 'C++' },
  hpp: { id: 'cpp', label: 'C++' },
  hxx: { id: 'cpp', label: 'C++' },
  rs: { id: 'rust', label: 'Rust' },
  py: { id: 'python', label: 'Python' },
  js: { id: 'javascript', label: 'JavaScript' },
  mjs: { id: 'javascript', label: 'JavaScript' },
  cjs: { id: 'javascript', label: 'JavaScript' },
  jsx: { id: 'javascript', label: 'JavaScript' },
  ts: { id: 'typescript', label: 'TypeScript' },
  mts: { id: 'typescript', label: 'TypeScript' },
  cts: { id: 'typescript', label: 'TypeScript' },
  tsx: { id: 'typescript', label: 'TypeScript JSX' },
  java: { id: 'java', label: 'Java' },
  html: { id: 'html', label: 'HTML' },
  htm: { id: 'html', label: 'HTML' },
  css: { id: 'css', label: 'CSS' },
  scss: { id: 'css', label: 'CSS' },
  json: { id: 'json', label: 'JSON' },
  md: { id: 'markdown', label: 'Markdown' },
  markdown: { id: 'markdown', label: 'Markdown' },
  sh: { id: 'bash', label: 'Bash' },
  bash: { id: 'bash', label: 'Bash' },
  zsh: { id: 'bash', label: 'Shell' },
  toml: { id: 'toml', label: 'TOML' },
};

export function languageForPath(path: string): LanguageInfo {
  const extension = path.split('.').pop()?.toLowerCase() || '';
  return byExtension[extension] || { id: 'plain', label: 'Plain Text' };
}

export function lspLanguageForPath(path: string): string | null {
  const language = languageForPath(path).id;
  if (['cpp', 'rust', 'python', 'javascript', 'typescript', 'java', 'html', 'css'].includes(language)) {
    return language;
  }
  const extension = path.split('.').pop()?.toLowerCase();
  if (extension === 'go') return 'go';
  if (extension === 'c') return 'c';
  return null;
}

export async function loadLanguage(path: string): Promise<Extension | null> {
  const language = languageForPath(path).id;
  switch (language) {
    case 'cpp': {
      const { cpp } = await import('@codemirror/lang-cpp');
      return cpp();
    }
    case 'rust': {
      const { rust } = await import('@codemirror/lang-rust');
      return rust();
    }
    case 'python': {
      const { python } = await import('@codemirror/lang-python');
      return python();
    }
    case 'javascript':
    case 'typescript': {
      const { javascript } = await import('@codemirror/lang-javascript');
      return javascript({
        typescript: language === 'typescript',
        jsx: path.toLowerCase().endsWith('.jsx') || path.toLowerCase().endsWith('.tsx'),
      });
    }
    case 'java': {
      const { java } = await import('@codemirror/lang-java');
      return java();
    }
    case 'html': {
      const { html } = await import('@codemirror/lang-html');
      return html();
    }
    case 'css': {
      const { css } = await import('@codemirror/lang-css');
      return css();
    }
    case 'json': {
      const { json } = await import('@codemirror/lang-json');
      return json();
    }
    case 'markdown': {
      const { markdown } = await import('@codemirror/lang-markdown');
      return markdown();
    }
    case 'toml': {
      const [{ StreamLanguage }, { toml }] = await Promise.all([
        import('@codemirror/language'),
        import('@codemirror/legacy-modes/mode/toml'),
      ]);
      return StreamLanguage.define(toml);
    }
    case 'bash': {
      const [{ StreamLanguage }, { shell }] = await Promise.all([
        import('@codemirror/language'),
        import('@codemirror/legacy-modes/mode/shell'),
      ]);
      return StreamLanguage.define(shell);
    }
    default:
      return null;
  }
}
