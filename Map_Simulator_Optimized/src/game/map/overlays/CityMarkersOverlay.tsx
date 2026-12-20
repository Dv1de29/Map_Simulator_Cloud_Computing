import { useCallback } from 'react';
import { colorIntToHex } from '../../describe';
import type { CityInfo, EmpireInfo } from '../../types';
import { ScreenCanvas, type ScreenDraw } from '../components/ScreenCanvas';
import { drawCityMarker } from '../draw/markers';

/** Every city in its owner's colour; capitals as stars. */
export function CityMarkersOverlay({ cities, empires }: { cities: CityInfo[]; empires: EmpireInfo[] }) {
    const draw = useCallback<ScreenDraw>((ctx, p) => {
        const colors = new Map(empires.map(e => [e.seat, colorIntToHex(e.color)]));
        for (const city of cities) {
            const [x, y] = p.tileCentre(city.tile);
            drawCityMarker(ctx, city, colors.get(city.owner) ?? '#fff', x, y);
        }
    }, [cities, empires]);
    return <ScreenCanvas draw={draw} />;
}
