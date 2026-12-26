// js/haptics.js - lightweight browser Vibration API wrapper

function vibrate(ms: number) {
    try {
        if (typeof navigator !== 'undefined' && navigator.vibrate) {
            navigator.vibrate(ms);
        }
    } catch {
        // Ignore unsupported environments
    }
}

export function hapticLight() {
    vibrate(15);
}

export function hapticMedium() {
    vibrate(30);
}

export function hapticSuccess() {
    vibrate(25);
}

export function hapticLongPress() {
    vibrate(45);
}
