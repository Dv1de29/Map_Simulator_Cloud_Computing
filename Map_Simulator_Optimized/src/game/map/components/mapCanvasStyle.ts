import type { CSSProperties } from 'react';

/** Style for a canvas stretched over the whole map (one canvas pixel per tile, or a multiple). */
export const MAP_CANVAS_STYLE: CSSProperties = {
    position: 'absolute', inset: 0, width: '100%', height: '100%', imageRendering: 'pixelated',
};
