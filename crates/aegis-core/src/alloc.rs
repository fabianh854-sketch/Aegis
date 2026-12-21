//! Allocator, der Speicher vor der Freigabe nullt.

use std::alloc::{GlobalAlloc, Layout, System};

/// Nullt jeden Block, bevor er freigegeben wird. Als `#[global_allocator]` im Programm eintragen,
/// das den Tresor öffnet.
///
/// `Zeroizing` löscht nur den eigenen Puffer. Kopien, die andere beim Wachsen oder Umformen anlegen
/// (serde_json beim Speichern und Laden, Textfelder der Oberfläche), blieben sonst im freigegebenen
/// Speicher stehen, auch nach dem Sperren. Nicht erfasst sind Stack, Auslagerungsdatei und Speicher,
/// den Windows selbst verwaltet.
pub struct ZeroizingAlloc<A = System>(pub A);

// SAFETY: Reicht Anfragen unverändert an den inneren Allocator weiter und schreibt vor der Freigabe
// nur in den Block, der dem Aufrufer bis dahin gehört (`layout.size()` Bytes ab `ptr`).
// `realloc` bleibt absichtlich beim Standard des Traits: neuer Block, kopieren, alten über `dealloc`
// freigeben. Das `realloc` des inneren Allocators könnte den alten Block ungelöscht zurücklassen.
unsafe impl<A: GlobalAlloc> GlobalAlloc for ZeroizingAlloc<A> {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        self.0.alloc(layout)
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        self.0.alloc_zeroed(layout)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        ptr.write_bytes(0, layout.size());
        // Sonst dürfte der Compiler das Nullen streichen, weil den Block danach niemand mehr liest.
        zeroize::optimization_barrier(&*std::ptr::slice_from_raw_parts(ptr, layout.size()));
        self.0.dealloc(ptr, layout)
    }
}
