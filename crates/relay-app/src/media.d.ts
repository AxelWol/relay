/** Whether loading costs nothing. */
export function relay_wifi(): boolean;
export function relay_viewer_open(id: string): void;
export function relay_viewer_do(id: string, what: 'larger' | 'smaller' | 'side'): void;
export function relay_viewer_go(id: string, index: number): void;
export function relay_viewer_closed(id: string): void;
export function relay_pdf_open(bytes: Uint8Array): Promise<Float64Array>;
export function relay_pdf_page(id: number, page: number, width: number): Promise<string>;
export function relay_pdf_text(id: number, page: number): Promise<string>;
export function relay_pdf_close(id: number): void;
