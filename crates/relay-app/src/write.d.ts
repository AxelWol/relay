export type Format = 'bold' | 'italic' | 'heading' | 'subheading' | 'bullets' | 'numbers' | 'mention';
export function relay_write(id: string, what: Format): void;
export function relay_write(id: string, what: 'insert', text: string): void;
export function relay_complete(id: string, value: string): void;
export function relay_write_keys(): void;
