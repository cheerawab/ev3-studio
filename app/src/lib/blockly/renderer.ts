// The zelos renderer with one change: a block that starts with a drop-down keeps it at the left
// edge. Stock zelos pushes any first element that is not plain text to the right of the notch
// (48 units), which left an empty stretch at the start of every motor block.
import * as Blockly from 'blockly/core';

class Ev3RenderInfo extends Blockly.zelos.RenderInfo {
  protected override adjustXPosition_(): void {
    // no shifting past the notch: fields start where text would
  }
}

class Ev3Renderer extends Blockly.zelos.Renderer {
  protected override makeRenderInfo_(block: Blockly.BlockSvg): Blockly.zelos.RenderInfo {
    return new Ev3RenderInfo(this, block);
  }
}

export const RENDERER = 'ev3_zelos';

let done = false;
export function registerRenderer(): void {
  if (done) return;
  done = true;
  Blockly.blockRendering.register(RENDERER, Ev3Renderer);
}
