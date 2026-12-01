// The example programs (examples/*.ev3s at the repo root), bundled as text.
import hello from '../../../examples/hello.ev3s?raw';
import motorTouch from '../../../examples/motor_touch.ev3s?raw';
import dino from '../../../examples/dino.ev3s?raw';
import fishing from '../../../examples/fishing.ev3s?raw';

export interface Example {
  id: string;
  /** i18n keys */
  title: string;
  desc: string;
  /** card icon, drawn by Examples.svelte (Lucide) */
  icon: 'hello' | 'motor' | 'game' | 'fish';
  source: string;
}

export const EXAMPLES: Example[] = [
  { id: 'hello', title: 'ex.hello', desc: 'ex.hello_desc', icon: 'hello', source: hello },
  { id: 'motor_touch', title: 'ex.motor_touch', desc: 'ex.motor_touch_desc', icon: 'motor', source: motorTouch },
  { id: 'dino', title: 'ex.dino', desc: 'ex.dino_desc', icon: 'game', source: dino },
  { id: 'fishing', title: 'ex.fishing', desc: 'ex.fishing_desc', icon: 'fish', source: fishing },
];
