/** Copies an RGBA image the engine rendered into WASM memory onto a canvas. */
export function blitWasmImage(
    ctx: CanvasRenderingContext2D,
    memory: WebAssembly.Memory,
    ptr: number,
    width: number,
    height: number,
) {
    const view = new Uint8ClampedArray(memory.buffer, ptr, width * height * 4);
    // Copy: the WASM buffer can move or be overwritten before the canvas reads it.
    ctx.putImageData(new ImageData(new Uint8ClampedArray(view), width, height), 0, 0);
}
