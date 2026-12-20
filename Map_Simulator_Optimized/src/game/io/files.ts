/** Browser file helpers: download a file, and let the user pick one. */

export function downloadFile(name: string, content: string, type = 'application/json') {
    const url = URL.createObjectURL(new Blob([content], { type }));
    const a = document.createElement('a');
    a.href = url;
    a.download = name;
    document.body.appendChild(a);
    a.click();
    a.remove();
    // Give the browser a moment to start the download before revoking.
    setTimeout(() => URL.revokeObjectURL(url), 1000);
}

/** Opens the file picker; resolves with the chosen file's text, or null if cancelled. */
export function pickTextFile(accept: string): Promise<string | null> {
    return new Promise(resolve => {
        const input = document.createElement('input');
        input.type = 'file';
        input.accept = accept;
        input.onchange = () => {
            const file = input.files?.[0];
            if (!file) return resolve(null);
            file.text().then(resolve, () => resolve(null));
        };
        input.oncancel = () => resolve(null);
        input.click();
    });
}

/** A file-name-safe version of `name`. */
export function fileSafe(name: string): string {
    return name.trim().replace(/[^\w-]+/g, '_').replace(/^_+|_+$/g, '') || 'game';
}
