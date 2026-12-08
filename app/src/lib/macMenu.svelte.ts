// Native macOS menu bar (desktop app). The menu is described here (translated labels, shortcuts,
// check marks) and built by the Rust side (app/src-tauri/src/menu.rs, command `set_menu`); a click
// on an app item comes back as the `menu` event and runs the same action as the toolbar.
import { app } from './state.svelte';
import type { EditorMode, Lang } from './types';
import type { ThemeSetting } from './state.svelte';
import { t } from './i18n';
import * as act from './actions.svelte';
import { checkForUpdate } from './updater.svelte';

type Item =
  | { kind: 'item'; id: string; label: string; accel?: string; enabled?: boolean }
  | { kind: 'check'; id: string; label: string; checked: boolean; accel?: string }
  | { kind: 'separator' }
  | { kind: 'system'; name: string; label?: string }
  | { kind: 'submenu'; label: string; items: Item[] };

export interface MenuSpec {
  label: string;
  items: Item[];
  role?: 'window' | 'help';
}

export interface MenuState {
  lang: Lang;
  mode: EditorMode;
  theme: ThemeSetting;
  sound: boolean;
}

const sep: Item = { kind: 'separator' };
const item = (id: string, accel?: string): Item => ({ kind: 'item', id, label: t(`menu.${id}`), accel });
const sys = (name: string, key = name): Item => ({ kind: 'system', name, label: t(`menu.${key}`) });

/** The whole menu bar for the current language and state. */
export function buildMenuSpec(s: MenuState): MenuSpec[] {
  const check = (id: string, label: string, checked: boolean, accel?: string): Item => ({ kind: 'check', id, label, checked, accel });
  return [
    {
      label: 'EV3 Studio',
      items: [sys('about'), item('check_update'), sep, item('settings', 'CmdOrCtrl+,'), sep, sys('services'), sep, sys('hide'), sys('hide_others'), sys('show_all'), sep, sys('quit')],
    },
    {
      label: t('menu.file'),
      items: [
        item('new', 'CmdOrCtrl+N'),
        item('open', 'CmdOrCtrl+O'),
        sep,
        item('save', 'CmdOrCtrl+S'),
        item('save_as', 'Shift+CmdOrCtrl+S'),
        sep,
        item('export', 'CmdOrCtrl+E'),
        item('compile', 'CmdOrCtrl+B'),
        item('sd'),
        sep,
        sys('close_window', 'close'),
      ],
    },
    {
      label: t('menu.edit'),
      items: [item('undo', 'CmdOrCtrl+Z'), item('redo', 'Shift+CmdOrCtrl+Z'), sep, sys('cut'), sys('copy'), sys('paste'), sys('select_all')],
    },
    {
      label: t('menu.view'),
      items: [
        check('mode:blocks', t('menu.blocks'), s.mode === 'blocks', 'CmdOrCtrl+1'),
        check('mode:text', t('menu.text'), s.mode === 'text', 'CmdOrCtrl+2'),
        check('mode:split', t('menu.split'), s.mode === 'split', 'CmdOrCtrl+3'),
        sep,
        {
          kind: 'submenu',
          label: t('menu.theme'),
          items: (['system', 'light', 'dark'] as const).map((th) => check(`theme:${th}`, t(`set.theme_${th}`), s.theme === th)),
        },
        {
          kind: 'submenu',
          label: t('menu.language'),
          items: [check('lang:zh-Hant', '繁體中文', s.lang === 'zh-Hant'), check('lang:en', 'English', s.lang === 'en')],
        },
        sep,
        sys('fullscreen'),
      ],
    },
    {
      label: t('menu.run'),
      items: [
        item('simulate', 'F5'),
        item('stop', 'Shift+F5'),
        item('reset', 'Shift+CmdOrCtrl+R'),
        check('sound', t('menu.sound'), s.sound),
        sep,
        item('connect'),
        item('download', 'F6'),
        item('download_only', 'Shift+F6'),
      ],
    },
    { label: t('menu.window'), role: 'window', items: [sys('minimize'), sys('zoom')] },
    { label: t('menu.help'), role: 'help', items: [] },
  ];
}

/** Runs a menu (or keyboard) action by id. Returns false for an unknown id. */
export function runAction(id: string): boolean {
  const [name, arg] = id.split(':');
  switch (name) {
    case 'check_update':
      void checkForUpdate(true);
      break;
    case 'settings':
      act.ui.settingsOpen = true;
      break;
    case 'new':
      void act.newProgram();
      break;
    case 'open':
      void act.openFile();
      break;
    case 'save':
      void act.save(false);
      break;
    case 'save_as':
      void act.save(true);
      break;
    case 'export':
      void act.exportEv3();
      break;
    case 'compile':
      void act.compileRbf();
      break;
    case 'sd':
      void act.saveToSd();
      break;
    case 'undo':
      act.undo();
      break;
    case 'redo':
      act.redo();
      break;
    case 'mode':
      act.setMode(arg as EditorMode);
      break;
    case 'theme':
      act.changeTheme(arg as ThemeSetting);
      break;
    case 'lang':
      act.changeLang(arg as Lang);
      break;
    case 'simulate':
      act.simulate();
      break;
    case 'stop':
      act.stopSim();
      break;
    case 'reset':
      act.resetSim();
      break;
    case 'sound':
      app.settings.sound = !app.settings.sound;
      act.saveSettings();
      break;
    case 'connect':
      act.connectBrick();
      break;
    case 'download':
      void act.downloadAndRun();
      break;
    case 'download_only':
      void act.downloadOnly();
      break;
    default:
      return false;
  }
  return true;
}

// A shortcut can reach both the page (keydown) and the menu (key equivalent); run it once.
let lastKey = { id: '', at: 0 };

/** The keyboard handler ran `id` (so the menu event of the same shortcut is skipped). */
export function noteKeyAction(id: string): void {
  lastKey = { id, at: performance.now() };
}

export function onMenuEvent(id: string): void {
  if (lastKey.id === id && performance.now() - lastKey.at < 300) return;
  runAction(id);
}

/** Desktop app on macOS: build the menu now and whenever language / mode / theme / sound change. */
export async function installMacMenu(): Promise<void> {
  if (!/Mac/i.test(navigator.platform || navigator.userAgent)) return;
  const [{ invoke }, { listen }] = await Promise.all([import('@tauri-apps/api/core'), import('@tauri-apps/api/event')]);
  await listen<string>('menu', (e) => onMenuEvent(e.payload));
  let last = '';
  $effect.root(() => {
    $effect(() => {
      const s: MenuState = { lang: app.lang, mode: app.mode, theme: app.settings.theme, sound: app.settings.sound };
      const spec = buildMenuSpec(s);
      const json = JSON.stringify(spec);
      if (json === last) return;
      last = json;
      invoke('set_menu', { spec }).catch((err) => console.warn('set_menu failed', err));
    });
  });
}
