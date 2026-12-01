// Autocomplete of the text language API (docs/LANGUAGE.md) + variables and blocks of the program.
import { snippetCompletion, type CompletionContext, type CompletionResult, type Completion } from '@codemirror/autocomplete';
import { t } from '../i18n';

/** [snippet template, i18n key of the description, type] */
const API: [string, string, string][] = [
  ['motor.${B}.on(${50})', 'api.motor_on', 'function'],
  ['motor.${B}.raw(${50})', 'api.motor_raw', 'function'],
  ['motor.${B}.on_for_rotations(${50}, ${1})', 'api.motor_on_for_rotations', 'function'],
  ['motor.${B}.on_for_degrees(${50}, ${360})', 'api.motor_on_for_degrees', 'function'],
  ['motor.${B}.on_for_seconds(${50}, ${1})', 'api.motor_on_for_seconds', 'function'],
  ['motor.${B}.off()', 'api.motor_off', 'function'],
  ['motor.${B}.coast()', 'api.motor_coast', 'function'],
  ['motor.${B}.reset()', 'api.motor_reset', 'function'],
  ['motor.${B}.degrees', 'api.motor_degrees', 'property'],
  ['motor.${B}.rotations', 'api.motor_rotations', 'property'],
  ['motor.${B}.speed', 'api.motor_speed', 'property'],
  ['medium.${A}.on(${50})', 'api.medium_on', 'function'],
  ['medium.${A}.on_for_degrees(${50}, ${90})', 'api.medium_on_for_degrees', 'function'],
  ['medium.${A}.off()', 'api.motor_off', 'function'],
  ['tank.${BC}.on(${50}, ${50})', 'api.tank_on', 'function'],
  ['tank.${BC}.on_for_rotations(${50}, ${50}, ${1})', 'api.tank_on_for', 'function'],
  ['tank.${BC}.off()', 'api.move_off', 'function'],
  ['steer.${BC}.on(${0}, ${50})', 'api.steer_on', 'function'],
  ['steer.${BC}.on_for_rotations(${0}, ${50}, ${1})', 'api.steer_on_for', 'function'],
  ['steer.${BC}.off()', 'api.move_off', 'function'],
  ['screen.clear()', 'api.screen_clear', 'function'],
  ['screen.text(${"Hello"}, ${0}, ${0})', 'api.screen_text', 'function'],
  ['screen.line(${0}, ${0}, ${177}, ${127})', 'api.screen_line', 'function'],
  ['screen.rect(${0}, ${0}, ${20}, ${10})', 'api.screen_rect', 'function'],
  ['screen.circle(${89}, ${64}, ${10})', 'api.screen_circle', 'function'],
  ['screen.pixel(${0}, ${0})', 'api.screen_pixel', 'function'],
  ['screen.update()', 'api.screen_update', 'function'],
  ['sound.tone(${440}, ${0.5})', 'api.sound_tone', 'function'],
  ['sound.stop()', 'api.sound_stop', 'function'],
  ['light.green()', 'api.light', 'function'],
  ['light.orange()', 'api.light', 'function'],
  ['light.red()', 'api.light', 'function'],
  ['light.off()', 'api.light_off', 'function'],
  ['timer(${1}).reset()', 'api.timer_reset', 'function'],
  ['timer(${1})', 'api.timer', 'property'],
  ['gyro(${2}).reset()', 'api.gyro_reset', 'function'],
  ['gyro(${2}).angle', 'api.gyro_angle', 'property'],
  ['gyro(${2}).rate', 'api.gyro_rate', 'property'],
  ['touch(${1}).pressed', 'api.touch', 'property'],
  ['color(${3}).color', 'api.color_color', 'property'],
  ['color(${3}).reflected', 'api.color_reflected', 'property'],
  ['color(${3}).ambient', 'api.color_ambient', 'property'],
  ['ultrasonic(${4}).cm', 'api.ultrasonic', 'property'],
  ['ultrasonic(${4}).inches', 'api.ultrasonic', 'property'],
  ['infrared(${4}).proximity', 'api.infrared', 'property'],
  ['button.center', 'api.button', 'property'],
  ['button.up', 'api.button', 'property'],
  ['button.down', 'api.button', 'property'],
  ['button.left', 'api.button', 'property'],
  ['button.right', 'api.button', 'property'],
  ['button.any', 'api.button', 'property'],
  ['button.id', 'api.button_id', 'property'],
  ['wait ${1}', 'api.wait', 'keyword'],
  ['wait until ${touch(1).pressed}', 'api.wait_until', 'keyword'],
  ['repeat ${10}:\n    ${pass}', 'api.repeat', 'keyword'],
  ['forever:\n    ${pass}', 'api.forever', 'keyword'],
  ['while ${True}:\n    ${pass}', 'api.while', 'keyword'],
  ['repeat until ${button.center}:\n    ${pass}', 'api.repeat_until', 'keyword'],
  ['if ${touch(1).pressed}:\n    ${pass}', 'api.if', 'keyword'],
  ['if ${touch(1).pressed}:\n    ${pass}\nelse:\n    ${pass}', 'api.if_else', 'keyword'],
  ['var ${name} = ${0}', 'api.var', 'keyword'],
  ['def ${name}():\n    ${pass}', 'api.def', 'keyword'],
  ['thread:\n    ${pass}', 'api.thread', 'keyword'],
  ['break', 'api.break', 'keyword'],
  ['stop', 'api.stop', 'keyword'],
  ['random(${1}, ${10})', 'api.random', 'function'],
  ['abs(${x})', 'api.math', 'function'],
  ['sqrt(${x})', 'api.math', 'function'],
  ['round(${x})', 'api.math', 'function'],
  ['floor(${x})', 'api.math', 'function'],
  ['ceil(${x})', 'api.math', 'function'],
  ['min(${a}, ${b})', 'api.math', 'function'],
  ['max(${a}, ${b})', 'api.math', 'function'],
  ['sin(${deg})', 'api.trig', 'function'],
  ['cos(${deg})', 'api.trig', 'function'],
  ['len(${list})', 'api.len', 'function'],
];

/** Label shown in the list: the template without snippet markers. */
export function labelOf(template: string): string {
  return template.replace(/\$\{([^}]*)\}/g, '$1').split('\n')[0];
}

function apiCompletions(): Completion[] {
  return API.map(([tpl, key, type]) =>
    snippetCompletion(tpl, { label: labelOf(tpl), detail: t(key), type, boost: type === 'keyword' ? 1 : 0 }),
  );
}

/** Variables (`var x`) and blocks (`def f(`) declared in the text. */
export function programNames(text: string): { vars: string[]; defs: string[] } {
  const vars = [...text.matchAll(/^var\s+([A-Za-z_]\w*)/gm)].map((m) => m[1]);
  const defs = [...text.matchAll(/^def\s+([A-Za-z_]\w*)/gm)].map((m) => m[1]);
  return { vars, defs };
}

export function ev3sCompletions(ctx: CompletionContext): CompletionResult | null {
  const word = ctx.matchBefore(/[A-Za-z_][\w.()]*$/);
  if (!word && !ctx.explicit) return null;
  const line = ctx.state.doc.lineAt(ctx.pos);
  if (/#/.test(line.text.slice(0, ctx.pos - line.from))) return null;
  const { vars, defs } = programNames(ctx.state.doc.toString());
  const opts: Completion[] = [
    ...apiCompletions(),
    ...vars.map((v) => ({ label: v, type: 'variable', detail: t('api.variable') })),
    ...defs.map((d) => ({ label: `${d}()`, apply: `${d}(`, type: 'function', detail: t('api.myblock') })),
  ];
  return { from: word ? word.from : ctx.pos, options: opts, validFor: /^[\w.()]*$/ };
}
