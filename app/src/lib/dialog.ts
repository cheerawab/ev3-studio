// Small in-page dialogs (text prompt / confirm). window.prompt/confirm are not reliable inside
// desktop webviews, and these look the same everywhere.
import { t } from './i18n';

function build(message: string, withInput: boolean, def: string, withCancel = true): Promise<string | null> {
  return new Promise((resolve) => {
    const overlay = document.createElement('div');
    overlay.className = 'ev3-dialog-overlay';
    const box = document.createElement('div');
    box.className = 'ev3-dialog';
    box.setAttribute('role', 'dialog');
    box.setAttribute('aria-modal', 'true');
    const p = document.createElement('p');
    p.textContent = message;
    box.appendChild(p);
    let input: HTMLInputElement | null = null;
    if (withInput) {
      input = document.createElement('input');
      input.type = 'text';
      input.value = def;
      input.setAttribute('data-testid', 'dialog-input');
      box.appendChild(input);
    }
    const row = document.createElement('div');
    row.className = 'ev3-dialog-buttons';
    const cancel = document.createElement('button');
    cancel.textContent = t('dlg.cancel');
    const ok = document.createElement('button');
    ok.textContent = t('dlg.ok');
    ok.className = 'primary';
    ok.setAttribute('data-testid', 'dialog-ok');
    if (withCancel) row.append(cancel, ok);
    else row.append(ok);
    box.appendChild(row);
    overlay.appendChild(box);
    document.body.appendChild(overlay);
    const close = (v: string | null) => {
      overlay.remove();
      resolve(v);
    };
    ok.onclick = () => close(input ? input.value : 'ok');
    cancel.onclick = () => close(null);
    overlay.onclick = (e) => e.target === overlay && close(null);
    box.onkeydown = (e) => {
      // Enter that only confirms the input method's choice (Chinese, Japanese ...) is not "OK"
      if (e.isComposing || e.keyCode === 229) {
        e.stopPropagation();
        return;
      }
      if (e.key === 'Enter') {
        e.preventDefault();
        close(input ? input.value : 'ok');
      } else if (e.key === 'Escape') {
        e.preventDefault();
        close(null);
      }
      e.stopPropagation();
    };
    setTimeout(() => (input ?? ok).focus(), 0);
    if (input) input.select();
  });
}

export function askText(message: string, def = ''): Promise<string | null> {
  return build(message, true, def);
}

/** Message with only an OK button. */
export async function showMessage(message: string): Promise<void> {
  await build(message, false, '', false);
}

export async function askConfirm(message: string): Promise<boolean> {
  return (await build(message, false, '')) !== null;
}
