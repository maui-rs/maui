export function connect(id: string, width: number, height: number, density: number): boolean
export function frame(): number
export function clipboardText(): string | undefined
export function clipboardResult(id: number, status: number, text?: string): void
export function shouldClose(): boolean
export function lifecycle(event: number): void
export function touch(type: number, id: number, x: number, y: number, timestamp: number): void
export function crown(delta: number): void
export function pointer(action: number, button: number, x: number, y: number, flags: number, dx: number, dy: number): void
export function key(down: boolean, code: number, unicode: number, flags: number): void
export function resetInput(): void
export function registerWake(callback: () => void): void
export function host(message?: string): string | undefined
