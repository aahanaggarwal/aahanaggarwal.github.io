//! The Lean object model.
//!
//! This is a direct port of the object representation defined by Lean's `lean.h` and
//! `runtime/object.cpp`: objects carry an 8-byte header with a reference count, the number of
//! object fields (or the element size of scalar arrays), and a tag; scalars are tagged pointers
//! with the low bit set. Reference counts are positive for objects owned by one thread, negative
//! for objects shared between threads (adjusted atomically), and zero for persistent objects,
//! which are never freed.
//!
//! Every function here is `unsafe`: callers must pass values that satisfy the representation
//! invariants of Lean's compiler output. Generated code upholds them by construction; the public
//! facade layer only produces values through these functions.

#![allow(clippy::missing_safety_doc)]

use num_bigint::{BigInt, Sign};
use num_traits::ToPrimitive;
use std::alloc::{Layout, alloc, dealloc};
use std::cmp::Ordering as CmpOrdering;
use std::ptr;
use std::sync::atomic::{AtomicI32, Ordering};
#[cfg(target_pointer_width = "64")]
use std::sync::atomic::AtomicPtr;
#[cfg(target_pointer_width = "32")]
use std::sync::atomic::AtomicU64;

pub const LEAN_CLOSURE_MAX_ARGS: usize = 16;
pub const LEAN_MAX_CTOR_TAG: u8 = 243;
pub const LEAN_PROMISE: u8 = 244;
pub const LEAN_CLOSURE: u8 = 245;
pub const LEAN_ARRAY: u8 = 246;
pub const LEAN_STRUCT_ARRAY: u8 = 247;
pub const LEAN_SCALAR_ARRAY: u8 = 248;
pub const LEAN_STRING: u8 = 249;
pub const LEAN_MPZ: u8 = 250;
pub const LEAN_THUNK: u8 = 251;
pub const LEAN_TASK: u8 = 252;
pub const LEAN_REF: u8 = 253;
pub const LEAN_EXTERNAL: u8 = 254;
pub const LEAN_RESERVED: u8 = 255;

pub const LEAN_MAX_CTOR_FIELDS: u32 = 256;
pub const LEAN_MAX_CTOR_SCALARS_SIZE: usize = 1024;
/// Largest natural number represented as a tagged scalar (63 bits on all targets).
pub const LEAN_MAX_SMALL_NAT: u64 = u64::MAX >> 1;
/// Largest signed integer represented as a tagged scalar (+2^62 - 1 on all targets).
pub const LEAN_MAX_SMALL_INT: i64 = (1i64 << 62) - 1;
/// Smallest signed integer represented as a tagged scalar (-2^62 on all targets).
pub const LEAN_MIN_SMALL_INT: i64 = -(1i64 << 62);

/// MPZ object payload kind stored in `Object.other`.
pub const MPZ_KIND_I128: u8 = 0;
pub const MPZ_KIND_BIG: u8 = 1;

const LEAN_RC_STICKY: i32 = i32::MIN + 0x1000_0000;
const LEAN_RC_STICKY_DROP: i32 = i32::MIN + 0x2000_0000;
const LEAN_RC_INC_MAX: usize = 0x10000;
const LEAN_RC_STUCK_ST: i32 = i32::MIN + LEAN_RC_INC_MAX as i32;

/// The object header, laid out exactly like Lean's `lean_object`.
#[repr(C)]
pub struct Object {
    rc: AtomicI32,
    cs_sz: u16,
    other: u8,
    tag: u8,
}

/// A Lean value: a pointer to a heap object (low bit 0), or a 63-bit tagged scalar (low bit 1).
/// Always 8 bytes wide, including on 32-bit WebAssembly, so 63-bit `Nat` and signed 63-bit `Int`
/// values stay unboxed without heap allocation.
#[cfg(target_pointer_width = "64")]
#[repr(transparent)]
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct Obj(*mut Object);

/// A Lean value on 32-bit targets (such as `wasm32`): 64-bit tagged representation where low bit 0
/// holds a zero-extended 32-bit heap pointer and low bit 1 holds a 63-bit scalar.
#[cfg(target_pointer_width = "32")]
#[repr(transparent)]
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct Obj(u64);

/// Atomic slot holding an [`Obj`] (pointer or 63-bit scalar).
#[cfg(target_pointer_width = "64")]
#[repr(transparent)]
pub struct AtomicObj(AtomicPtr<Object>);

/// Atomic slot holding an [`Obj`] on 32-bit targets.
#[cfg(target_pointer_width = "32")]
#[repr(transparent)]
pub struct AtomicObj(AtomicU64);

impl AtomicObj {
    #[inline(always)]
    pub const fn null() -> Self {
        #[cfg(target_pointer_width = "64")]
        {
            AtomicObj(AtomicPtr::new(ptr::null_mut()))
        }
        #[cfg(target_pointer_width = "32")]
        {
            AtomicObj(AtomicU64::new(0))
        }
    }

    #[inline(always)]
    pub fn new(o: Obj) -> Self {
        #[cfg(target_pointer_width = "64")]
        {
            AtomicObj(AtomicPtr::new(o.0))
        }
        #[cfg(target_pointer_width = "32")]
        {
            AtomicObj(AtomicU64::new(o.0))
        }
    }

    #[inline(always)]
    pub fn load(&self, ordering: Ordering) -> Obj {
        #[cfg(target_pointer_width = "64")]
        {
            Obj(self.0.load(ordering))
        }
        #[cfg(target_pointer_width = "32")]
        {
            Obj(self.0.load(ordering))
        }
    }

    #[inline(always)]
    pub fn store(&self, o: Obj, ordering: Ordering) {
        #[cfg(target_pointer_width = "64")]
        {
            self.0.store(o.0, ordering)
        }
        #[cfg(target_pointer_width = "32")]
        {
            self.0.store(o.0, ordering)
        }
    }

    #[inline(always)]
    pub fn swap(&self, o: Obj, ordering: Ordering) -> Obj {
        #[cfg(target_pointer_width = "64")]
        {
            Obj(self.0.swap(o.0, ordering))
        }
        #[cfg(target_pointer_width = "32")]
        {
            Obj(self.0.swap(o.0, ordering))
        }
    }
}

/// An [`Obj`] moved between threads. The object must have been marked multi-threaded (or be
/// persistent or a scalar) before it is shared.
#[derive(Copy, Clone)]
pub struct SendObj(pub Obj);
unsafe impl Send for SendObj {}
unsafe impl Sync for SendObj {}

#[cfg(target_pointer_width = "64")]
impl Obj {
    #[inline(always)]
    pub fn is_scalar(self) -> bool {
        (self.0.addr() & 1) == 1
    }

    #[inline(always)]
    pub fn ptr(self) -> *mut Object {
        self.0
    }

    #[inline(always)]
    pub fn addr(self) -> usize {
        self.0.addr()
    }

    #[inline(always)]
    pub fn raw_bits(self) -> u64 {
        self.0.addr() as u64
    }

    #[inline(always)]
    pub fn from_scalar_bits(bits: u64) -> Obj {
        Obj(ptr::without_provenance_mut(bits as usize))
    }

    /// The null object pointer, used only as the "absent" state of thunk and task slots.
    #[inline(always)]
    pub const fn null() -> Obj {
        Obj(ptr::null_mut())
    }

    #[inline(always)]
    pub fn is_null(self) -> bool {
        self.0.is_null()
    }

    #[inline(always)]
    pub fn from_raw(p: *mut Object) -> Obj {
        Obj(p)
    }
}

#[cfg(target_pointer_width = "32")]
impl Obj {
    #[inline(always)]
    pub const fn is_scalar(self) -> bool {
        (self.0 & 1) == 1
    }

    #[inline(always)]
    pub fn ptr(self) -> *mut Object {
        ptr::with_exposed_provenance_mut(self.0 as usize)
    }

    #[inline(always)]
    pub const fn addr(self) -> usize {
        self.0 as usize
    }

    #[inline(always)]
    pub const fn raw_bits(self) -> u64 {
        self.0
    }

    #[inline(always)]
    pub const fn from_scalar_bits(bits: u64) -> Obj {
        Obj(bits)
    }

    /// The null object pointer, used only as the "absent" state of thunk and task slots.
    #[inline(always)]
    pub const fn null() -> Obj {
        Obj(0)
    }

    #[inline(always)]
    pub const fn is_null(self) -> bool {
        self.0 == 0
    }

    #[inline(always)]
    pub fn from_raw(p: *mut Object) -> Obj {
        Obj(p.expose_provenance() as u64)
    }
}

// ---------------------------------------------------------------------------------------------
// Scalars
// ---------------------------------------------------------------------------------------------

#[inline(always)]
pub fn lean_box_u64(n: u64) -> Obj {
    Obj::from_scalar_bits((n << 1) | 1)
}

#[inline(always)]
pub fn lean_unbox_u64(o: Obj) -> u64 {
    o.raw_bits() >> 1
}

#[inline(always)]
pub fn lean_box_i64(n: i64) -> Obj {
    Obj::from_scalar_bits(((n as u64) << 1) | 1)
}

#[inline(always)]
pub fn lean_box(n: usize) -> Obj {
    lean_box_u64(n as u64)
}

#[inline(always)]
pub fn lean_unbox(o: Obj) -> usize {
    lean_unbox_u64(o) as usize
}

/// Unboxes a scalar `Nat` as a `usize` when it fits in `usize`.
#[inline(always)]
pub fn lean_try_unbox_usize(o: Obj) -> Option<usize> {
    if o.is_scalar() {
        usize::try_from(lean_unbox_u64(o)).ok()
    } else {
        None
    }
}

#[inline(always)]
pub fn lean_is_scalar(o: Obj) -> bool {
    o.is_scalar()
}

// ---------------------------------------------------------------------------------------------
// Header access
// ---------------------------------------------------------------------------------------------

#[inline(always)]
unsafe fn header<'a>(o: Obj) -> &'a Object {
    unsafe { &*o.ptr() }
}

#[inline(always)]
pub unsafe fn lean_ptr_tag(o: Obj) -> u8 {
    unsafe { (*o.ptr()).tag }
}

#[inline(always)]
pub unsafe fn lean_ptr_other(o: Obj) -> u32 {
    unsafe { (*o.ptr()).other as u32 }
}

#[inline(always)]
pub unsafe fn get_rc(o: Obj) -> i32 {
    unsafe { header(o).rc.load(Ordering::Relaxed) }
}

#[inline(always)]
unsafe fn set_rc(o: Obj, rc: i32) {
    unsafe { header(o).rc.store(rc, Ordering::Relaxed) }
}

#[inline(always)]
pub unsafe fn lean_is_mt(o: Obj) -> bool {
    unsafe { get_rc(o) < 0 }
}

#[inline(always)]
pub unsafe fn lean_is_st(o: Obj) -> bool {
    unsafe { get_rc(o) > 0 }
}

#[inline(always)]
pub unsafe fn lean_is_persistent(o: Obj) -> bool {
    unsafe { get_rc(o) == 0 }
}

#[inline(always)]
unsafe fn is_unstuck_mt(o: Obj) -> bool {
    unsafe { (get_rc(o) as u32) > (LEAN_RC_STICKY as u32) }
}

#[inline(always)]
unsafe fn is_never_freed(o: Obj) -> bool {
    unsafe { (get_rc(o) as u32) <= (LEAN_RC_STICKY_DROP as u32) }
}

#[inline(always)]
pub unsafe fn lean_obj_tag(o: Obj) -> u32 {
    if o.is_scalar() { lean_unbox(o) as u32 } else { unsafe { lean_ptr_tag(o) as u32 } }
}

#[inline(always)]
pub unsafe fn lean_is_exclusive(o: Obj) -> bool {
    unsafe { get_rc(o) == 1 }
}

#[inline(always)]
pub unsafe fn lean_is_exclusive_obj(o: Obj) -> u8 {
    unsafe { lean_is_exclusive(o) as u8 }
}

#[inline(always)]
pub unsafe fn lean_is_shared(o: Obj) -> bool {
    unsafe { get_rc(o) > 1 }
}

// ---------------------------------------------------------------------------------------------
// Allocation
// ---------------------------------------------------------------------------------------------

/// Bytes reserved before every object to record its allocation size.
const PREFIX: usize = 8;
const ALIGN: usize = 8;

/// Allocates `sz` bytes for an object. The header is left for the caller to initialize.
#[inline]
pub unsafe fn lean_alloc_object(sz: usize) -> Obj {
    let total = sz.checked_add(PREFIX).unwrap_or_else(|| lean_internal_panic_out_of_memory());
    let layout = Layout::from_size_align(total, ALIGN).unwrap_or_else(|_| lean_internal_panic_out_of_memory());
    unsafe {
        let base = alloc(layout);
        if base.is_null() {
            lean_internal_panic_out_of_memory();
        }
        (base as *mut usize).write(sz);
        Obj::from_raw(base.add(PREFIX) as *mut Object)
    }
}

/// Allocates a small object (constructor, thunk, reference, task, big number, external),
/// counting one heartbeat as Lean's `lean_alloc_small_object` does.
#[inline(always)]
pub unsafe fn lean_alloc_small_object(sz: usize) -> Obj {
    crate::io::inc_heartbeat();
    unsafe { lean_alloc_object(sz) }
}

/// The number of bytes allocated for `o`.
#[inline(always)]
pub unsafe fn lean_object_byte_size(o: Obj) -> usize {
    unsafe { *((o.ptr() as *mut u8).sub(PREFIX) as *const usize) }
}

#[inline]
unsafe fn dealloc_object(o: Obj) {
    unsafe {
        let base = (o.ptr() as *mut u8).sub(PREFIX);
        let sz = *(base as *const usize);
        dealloc(base, Layout::from_size_align_unchecked(sz + PREFIX, ALIGN));
    }
}

/// Releases the memory of `o` without touching the objects it references.
#[inline]
pub unsafe fn lean_free_object(o: Obj) {
    unsafe {
        if lean_ptr_tag(o) == LEAN_MPZ && lean_ptr_other(o) as u8 == MPZ_KIND_BIG {
            ptr::drop_in_place(&mut (*(o.ptr() as *mut MpzBigObject)).value);
        }
        dealloc_object(o);
    }
}

#[inline(always)]
pub unsafe fn lean_del_object(o: Obj) {
    if !o.is_scalar() {
        unsafe { lean_free_object(o) }
    }
}

#[inline(always)]
pub unsafe fn lean_set_st_header(o: Obj, tag: u8, other: u8) {
    unsafe {
        ptr::write(o.ptr(), Object { rc: AtomicI32::new(1), cs_sz: 0, other, tag });
    }
}

/// Initializes the header of an object that is shared between threads from the start
/// (reference count `-1`), as Lean's task objects are.
#[inline(always)]
pub unsafe fn lean_set_mt_header(o: Obj, tag: u8, other: u8) {
    unsafe {
        ptr::write(o.ptr(), Object { rc: AtomicI32::new(-1), cs_sz: 0, other, tag });
    }
}

// ---------------------------------------------------------------------------------------------
// Reference counting
// ---------------------------------------------------------------------------------------------

#[cold]
unsafe fn inc_ref_huge_n(o: Obj, n: usize) {
    unsafe {
        if lean_is_st(o) {
            let rc = get_rc(o);
            if n > (i32::MAX - rc) as usize {
                set_rc(o, LEAN_RC_STUCK_ST);
            } else {
                set_rc(o, rc + n as i32);
            }
        } else {
            let mut n = n;
            while n > 0 && is_unstuck_mt(o) {
                let chunk = n.min(LEAN_RC_INC_MAX);
                header(o).rc.fetch_sub(chunk as i32, Ordering::Relaxed);
                n -= chunk;
            }
        }
    }
}

#[inline(always)]
pub unsafe fn lean_inc_ref_n(o: Obj, n: usize) {
    unsafe {
        if n > LEAN_RC_INC_MAX {
            inc_ref_huge_n(o, n);
            return;
        }
        let rc = get_rc(o);
        if rc > 0 {
            // Wraps into the sticky range on overflow, as in `lean.h`.
            set_rc(o, (rc as u32).wrapping_add(n as u32) as i32);
        } else if is_unstuck_mt(o) {
            header(o).rc.fetch_sub(n as i32, Ordering::Relaxed);
        }
    }
}

#[inline(always)]
pub unsafe fn lean_inc_ref(o: Obj) {
    unsafe { lean_inc_ref_n(o, 1) }
}

#[inline(always)]
pub unsafe fn lean_inc(o: Obj) {
    if !o.is_scalar() {
        unsafe { lean_inc_ref(o) }
    }
}

#[inline(always)]
pub unsafe fn lean_inc_n(o: Obj, n: usize) {
    if !o.is_scalar() {
        unsafe { lean_inc_ref_n(o, n) }
    }
}

#[inline(always)]
pub unsafe fn lean_dec_ref(o: Obj) {
    unsafe {
        let rc = get_rc(o);
        if rc > 1 {
            set_rc(o, rc - 1);
        } else if rc != 0 {
            lean_dec_ref_cold(o);
        }
    }
}

#[inline(always)]
pub unsafe fn lean_dec(o: Obj) {
    if !o.is_scalar() {
        unsafe { lean_dec_ref(o) }
    }
}

/// Frees `o`, which is exclusive, after releasing the first `objs` object fields.
#[inline]
pub unsafe fn lean_dec_ref_known(o: Obj, objs: u32) {
    unsafe {
        if lean_is_exclusive(o) {
            for i in 0..objs {
                lean_dec(lean_ctor_get(o, i));
            }
            lean_free_object(o);
        } else {
            lean_dec_ref(o);
        }
    }
}

/// Inline stack buffer for iterative object deletion, avoiding heap allocation and zero-init.
struct DecStack {
    buf: [std::mem::MaybeUninit<Obj>; 32],
    len: usize,
    spill: Vec<Obj>,
}

impl DecStack {
    #[inline(always)]
    fn new() -> Self {
        Self { buf: [const { std::mem::MaybeUninit::uninit() }; 32], len: 0, spill: Vec::new() }
    }

    #[inline(always)]
    fn push(&mut self, o: Obj) {
        if self.len < 32 {
            self.buf[self.len].write(o);
            self.len += 1;
        } else {
            self.push_cold(o);
        }
    }

    #[cold]
    #[inline(never)]
    fn push_cold(&mut self, o: Obj) {
        self.spill.push(o);
    }

    #[inline(always)]
    fn pop(&mut self) -> Option<Obj> {
        if !self.spill.is_empty() {
            return self.spill.pop();
        }
        if self.len > 0 {
            self.len -= 1;
            Some(unsafe { self.buf[self.len].assume_init() })
        } else {
            None
        }
    }
}

#[cold]
#[inline(never)]
unsafe fn dec_mt_should_free(o: Obj) -> bool {
    unsafe {
        if is_never_freed(o) {
            return false;
        }
        header(o).rc.fetch_add(1, Ordering::AcqRel) == -1
    }
}

#[cold]
#[inline(never)]
pub unsafe fn lean_dec_ref_cold(o: Obj) {
    unsafe {
        if get_rc(o) != 1 && !dec_mt_should_free(o) {
            return;
        }
        let mut o = o;
        loop {
            let tag = lean_ptr_tag(o);
            if tag <= LEAN_MAX_CTOR_TAG {
                let n = lean_ctor_num_objs(o) as usize;
                if n > 0 {
                    let fields = lean_ctor_obj_cptr(o);
                    let mut next = Obj::null();
                    for i in 0..n {
                        let c = *fields.add(i);
                        if !c.is_scalar() {
                            let rc = get_rc(c);
                            if rc > 1 {
                                set_rc(c, rc - 1);
                            } else if rc == 1 || (rc != 0 && dec_mt_should_free(c)) {
                                if !next.is_null() {
                                    // More than one exclusive child: spill remaining fields to tree walker.
                                    let mut todo = DecStack::new();
                                    todo.push(next);
                                    todo.push(c);
                                    for j in (i + 1)..n {
                                        dec_into(*fields.add(j), &mut todo);
                                    }
                                    dealloc_object(o);
                                    dec_ref_tree(todo);
                                    return;
                                }
                                next = c;
                            }
                        }
                    }
                    dealloc_object(o);
                    if !next.is_null() {
                        o = next;
                        continue;
                    }
                    return;
                }
                dealloc_object(o);
                return;
            }
            if tag == LEAN_MPZ {
                if lean_ptr_other(o) as u8 == MPZ_KIND_BIG {
                    ptr::drop_in_place(&mut (*(o.ptr() as *mut MpzBigObject)).value);
                }
                dealloc_object(o);
                return;
            }
            if tag == LEAN_SCALAR_ARRAY || tag == LEAN_STRING {
                dealloc_object(o);
                return;
            }
            let mut todo = DecStack::new();
            del_core_non_ctor(o, tag, &mut todo);
            if let Some(next) = todo.pop() {
                todo.push(next);
                dec_ref_tree(todo);
            }
            return;
        }
    }
}

#[cold]
#[inline(never)]
unsafe fn dec_ref_tree(mut todo: DecStack) {
    unsafe {
        while let Some(mut o) = todo.pop() {
            loop {
                let tag = lean_ptr_tag(o);
                if tag <= LEAN_MAX_CTOR_TAG {
                    let n = lean_ctor_num_objs(o) as usize;
                    if n > 0 {
                        let fields = lean_ctor_obj_cptr(o);
                        let mut next = Obj::null();
                        for i in 0..n {
                            let c = *fields.add(i);
                            if !c.is_scalar() {
                                let rc = get_rc(c);
                                if rc > 1 {
                                    set_rc(c, rc - 1);
                                } else if rc == 1 || (rc != 0 && dec_mt_should_free(c)) {
                                    if !next.is_null() {
                                        todo.push(next);
                                    }
                                    next = c;
                                }
                            }
                        }
                        dealloc_object(o);
                        if !next.is_null() {
                            o = next;
                            continue;
                        }
                        break;
                    }
                    dealloc_object(o);
                    break;
                }
                if tag == LEAN_MPZ {
                    if lean_ptr_other(o) as u8 == MPZ_KIND_BIG {
                        ptr::drop_in_place(&mut (*(o.ptr() as *mut MpzBigObject)).value);
                    }
                    dealloc_object(o);
                    break;
                }
                if tag == LEAN_SCALAR_ARRAY || tag == LEAN_STRING {
                    dealloc_object(o);
                    break;
                }
                del_core_non_ctor(o, tag, &mut todo);
                break;
            }
        }
    }
}

#[inline(always)]
unsafe fn dec_into(o: Obj, todo: &mut DecStack) {
    unsafe {
        if o.is_scalar() {
            return;
        }
        let rc = get_rc(o);
        if rc > 1 {
            set_rc(o, rc - 1);
        } else if rc == 1 || (rc != 0 && dec_mt_should_free(o)) {
            todo.push(o);
        }
    }
}

/// Deletes a non-constructor, non-leaf `o`, queueing children that also reach zero.
#[inline(never)]
unsafe fn del_core_non_ctor(o: Obj, tag: u8, todo: &mut DecStack) {
    unsafe {
        match tag {
            LEAN_CLOSURE => {
                let n = lean_closure_num_fixed(o);
                let args = lean_closure_arg_cptr(o);
                for i in 0..n as usize {
                    dec_into(*args.add(i), todo);
                }
                dealloc_object(o);
            }
            LEAN_ARRAY => {
                let n = lean_array_size(o);
                let data = lean_array_cptr(o);
                for i in 0..n {
                    dec_into(*data.add(i), todo);
                }
                dealloc_object(o);
            }
            LEAN_THUNK => {
                let t = o.ptr() as *mut ThunkObject;
                let c = (*t).closure.load(Ordering::Acquire);
                if !c.is_null() {
                    dec_into(c, todo);
                }
                let v = (*t).value.load(Ordering::Acquire);
                if !v.is_null() {
                    dec_into(v, todo);
                }
                dealloc_object(o);
            }
            LEAN_REF => {
                let v = (*(o.ptr() as *mut RefObject)).value;
                if !v.is_null() {
                    dec_into(v, todo);
                }
                dealloc_object(o);
            }
            LEAN_TASK => crate::task::deactivate_task(o),
            LEAN_PROMISE => crate::task::deactivate_promise(o),
            LEAN_EXTERNAL => {
                let e = o.ptr() as *mut ExternalObject;
                ((*(*e).class).finalize)((*e).data);
                dealloc_object(o);
            }
            _ => lean_internal_panic_unreachable(),
        }
    }
}

/// Objects directly referenced by `o`, for the traversals that mark objects persistent or
/// multi-threaded.
unsafe fn for_each_child(o: Obj, mut f: impl FnMut(Obj)) {
    unsafe {
        let tag = lean_ptr_tag(o);
        if tag <= LEAN_MAX_CTOR_TAG {
            let fields = lean_ctor_obj_cptr(o);
            for i in 0..lean_ctor_num_objs(o) as usize {
                f(*fields.add(i));
            }
            return;
        }
        match tag {
            LEAN_SCALAR_ARRAY | LEAN_STRING | LEAN_MPZ => {}
            LEAN_EXTERNAL => {
                let e = o.ptr() as *mut ExternalObject;
                ((*(*e).class).for_each)((*e).data, &mut f);
            }
            LEAN_TASK => f(crate::task::lean_task_get(o)),
            LEAN_PROMISE => f(crate::task::promise_result_task(o)),
            LEAN_CLOSURE => {
                let args = lean_closure_arg_cptr(o);
                for i in 0..lean_closure_num_fixed(o) as usize {
                    f(*args.add(i));
                }
            }
            LEAN_ARRAY => {
                let data = lean_array_cptr(o);
                for i in 0..lean_array_size(o) {
                    f(*data.add(i));
                }
            }
            LEAN_THUNK => {
                let t = o.ptr() as *mut ThunkObject;
                let c = (*t).closure.load(Ordering::Acquire);
                if !c.is_null() {
                    f(c);
                }
                let v = (*t).value.load(Ordering::Acquire);
                if !v.is_null() {
                    f(v);
                }
            }
            LEAN_REF => {
                let v = (*(o.ptr() as *mut RefObject)).value;
                if !v.is_null() {
                    f(v);
                }
            }
            _ => lean_internal_panic_unreachable(),
        }
    }
}

/// Marks `o` and everything reachable from it as persistent: never freed, never counted.
pub unsafe fn lean_mark_persistent(o: Obj) {
    unsafe {
        let mut todo = vec![o];
        while let Some(o) = todo.pop() {
            if !o.is_scalar() && get_rc(o) != 0 {
                set_rc(o, 0);
                for_each_child(o, |c| todo.push(c));
            }
        }
    }
}

#[inline(always)]
unsafe fn is_unshared(o: Obj) -> bool {
    unsafe {
        let rc = get_rc(o);
        rc > 0 || rc <= LEAN_RC_STUCK_ST
    }
}

/// Marks `o` and everything reachable from it as shared between threads.
pub unsafe fn lean_mark_mt(o: Obj) {
    unsafe {
        if o.is_scalar() || !is_unshared(o) {
            return;
        }
        let mut todo = vec![o];
        while let Some(o) = todo.pop() {
            if !o.is_scalar() && is_unshared(o) {
                let rc = get_rc(o);
                let new_rc = if rc < 0 || -rc <= LEAN_RC_STICKY_DROP { LEAN_RC_STICKY } else { -rc };
                set_rc(o, new_rc);
                for_each_child(o, |c| todo.push(c));
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Constructor objects
// ---------------------------------------------------------------------------------------------

#[inline(always)]
pub unsafe fn lean_ctor_num_objs(o: Obj) -> u32 {
    unsafe { lean_ptr_other(o) }
}

#[inline(always)]
pub unsafe fn lean_ctor_obj_cptr(o: Obj) -> *mut Obj {
    unsafe { (o.ptr() as *mut u8).add(size_of::<Object>()) as *mut Obj }
}

#[inline(always)]
pub unsafe fn lean_ctor_scalar_cptr(o: Obj) -> *mut u8 {
    unsafe { lean_ctor_obj_cptr(o).add(lean_ctor_num_objs(o) as usize) as *mut u8 }
}

#[inline(always)]
pub unsafe fn lean_alloc_ctor(tag: u32, num_objs: u32, scalar_sz: usize) -> Obj {
    debug_assert!(
        tag <= LEAN_MAX_CTOR_TAG as u32 && num_objs < LEAN_MAX_CTOR_FIELDS && scalar_sz < LEAN_MAX_CTOR_SCALARS_SIZE
    );
    unsafe {
        let o = lean_alloc_small_object(size_of::<Object>() + size_of::<Obj>() * num_objs as usize + scalar_sz);
        lean_set_st_header(o, tag as u8, num_objs as u8);
        o
    }
}

#[inline(always)]
pub unsafe fn lean_ctor_get(o: Obj, i: u32) -> Obj {
    unsafe { *lean_ctor_obj_cptr(o).add(i as usize) }
}

#[inline(always)]
pub unsafe fn lean_ctor_set(o: Obj, i: u32, v: Obj) {
    unsafe { *lean_ctor_obj_cptr(o).add(i as usize) = v }
}

#[inline(always)]
pub unsafe fn lean_ctor_set_tag(o: Obj, tag: u8) {
    unsafe { (*o.ptr()).tag = tag }
}

#[inline(always)]
pub unsafe fn lean_ctor_release(o: Obj, i: u32) {
    unsafe {
        let slot = lean_ctor_obj_cptr(o).add(i as usize);
        lean_dec(*slot);
        *slot = lean_box(0);
    }
}

#[inline(always)]
pub unsafe fn lean_ctor_get_usize(o: Obj, i: u32) -> usize {
    unsafe { (lean_ctor_obj_cptr(o).add(i as usize) as *const usize).read_unaligned() }
}

#[inline(always)]
pub unsafe fn lean_ctor_set_usize(o: Obj, i: u32, v: usize) {
    unsafe { (lean_ctor_obj_cptr(o).add(i as usize) as *mut usize).write_unaligned(v) }
}

macro_rules! scalar_field {
    ($get:ident, $set:ident, $t:ty) => {
        #[inline(always)]
        pub unsafe fn $get(o: Obj, offset: usize) -> $t {
            unsafe { ((lean_ctor_obj_cptr(o) as *const u8).add(offset) as *const $t).read_unaligned() }
        }
        #[inline(always)]
        pub unsafe fn $set(o: Obj, offset: usize, v: $t) {
            unsafe { ((lean_ctor_obj_cptr(o) as *mut u8).add(offset) as *mut $t).write_unaligned(v) }
        }
    };
}

scalar_field!(lean_ctor_get_uint8, lean_ctor_set_uint8, u8);
scalar_field!(lean_ctor_get_uint16, lean_ctor_set_uint16, u16);
scalar_field!(lean_ctor_get_uint32, lean_ctor_set_uint32, u32);
scalar_field!(lean_ctor_get_uint64, lean_ctor_set_uint64, u64);
scalar_field!(lean_ctor_get_float, lean_ctor_set_float, f64);
scalar_field!(lean_ctor_get_float32, lean_ctor_set_float32, f32);

// ---------------------------------------------------------------------------------------------
// Closures
// ---------------------------------------------------------------------------------------------

#[repr(C)]
pub struct ClosureObject {
    header: Object,
    fun: *const (),
    arity: u16,
    num_fixed: u16,
    objs: [Obj; 0],
}

#[inline(always)]
pub unsafe fn lean_closure_fun(o: Obj) -> *const () {
    unsafe { (*(o.ptr() as *mut ClosureObject)).fun }
}

#[inline(always)]
pub unsafe fn lean_closure_arity(o: Obj) -> u32 {
    unsafe { (*(o.ptr() as *mut ClosureObject)).arity as u32 }
}

#[inline(always)]
pub unsafe fn lean_closure_num_fixed(o: Obj) -> u32 {
    unsafe { (*(o.ptr() as *mut ClosureObject)).num_fixed as u32 }
}

#[inline(always)]
pub unsafe fn lean_closure_arg_cptr(o: Obj) -> *mut Obj {
    unsafe { ptr::addr_of_mut!((*(o.ptr() as *mut ClosureObject)).objs) as *mut Obj }
}

/// Allocates a closure over `fun`, a Rust function taking `arity` boxed arguments (or, for
/// arities above [`LEAN_CLOSURE_MAX_ARGS`], a pointer to the argument array).
#[inline]
pub unsafe fn lean_alloc_closure(fun: *const (), arity: u32, num_fixed: u32) -> Obj {
    debug_assert!(arity > 0 && num_fixed < arity);
    unsafe {
        let o = lean_alloc_object(size_of::<ClosureObject>() + size_of::<Obj>() * num_fixed as usize);
        lean_set_st_header(o, LEAN_CLOSURE, 0);
        let c = o.ptr() as *mut ClosureObject;
        (*c).fun = fun;
        (*c).arity = arity as u16;
        (*c).num_fixed = num_fixed as u16;
        o
    }
}

#[inline(always)]
pub unsafe fn lean_closure_get(o: Obj, i: u32) -> Obj {
    unsafe { *lean_closure_arg_cptr(o).add(i as usize) }
}

#[inline(always)]
pub unsafe fn lean_closure_set(o: Obj, i: u32, a: Obj) {
    unsafe { *lean_closure_arg_cptr(o).add(i as usize) = a }
}

// ---------------------------------------------------------------------------------------------
// Arrays
// ---------------------------------------------------------------------------------------------

#[repr(C)]
pub struct ArrayObject {
    header: Object,
    size: usize,
    capacity: usize,
    data: [Obj; 0],
}

#[inline]
pub unsafe fn lean_alloc_array(size: usize, capacity: usize) -> Obj {
    let bytes = capacity
        .checked_mul(size_of::<Obj>())
        .and_then(|b| b.checked_add(size_of::<ArrayObject>()))
        .unwrap_or_else(|| lean_internal_panic_overflow());
    unsafe {
        let o = lean_alloc_object(bytes);
        lean_set_st_header(o, LEAN_ARRAY, 0);
        let a = o.ptr() as *mut ArrayObject;
        (*a).size = size;
        (*a).capacity = capacity;
        o
    }
}

#[inline(always)]
pub unsafe fn lean_array_size(o: Obj) -> usize {
    unsafe { (*(o.ptr() as *mut ArrayObject)).size }
}

#[inline(always)]
pub unsafe fn lean_array_capacity(o: Obj) -> usize {
    unsafe { (*(o.ptr() as *mut ArrayObject)).capacity }
}

#[inline(always)]
pub unsafe fn lean_array_set_size(o: Obj, size: usize) {
    unsafe { (*(o.ptr() as *mut ArrayObject)).size = size }
}

#[inline(always)]
pub unsafe fn lean_array_cptr(o: Obj) -> *mut Obj {
    unsafe { ptr::addr_of_mut!((*(o.ptr() as *mut ArrayObject)).data) as *mut Obj }
}

#[inline(always)]
pub unsafe fn lean_array_get_core(o: Obj, i: usize) -> Obj {
    unsafe { *lean_array_cptr(o).add(i) }
}

#[inline(always)]
pub unsafe fn lean_array_set_core(o: Obj, i: usize, v: Obj) {
    unsafe { *lean_array_cptr(o).add(i) = v }
}

#[repr(C)]
pub struct SArrayObject {
    header: Object,
    size: usize,
    capacity: usize,
    data: [u8; 0],
}

#[inline]
pub unsafe fn lean_alloc_sarray(elem_size: u32, size: usize, capacity: usize) -> Obj {
    let bytes = capacity
        .checked_mul(elem_size as usize)
        .and_then(|b| b.checked_add(size_of::<SArrayObject>()))
        .unwrap_or_else(|| lean_internal_panic_overflow());
    unsafe {
        let o = lean_alloc_object(bytes);
        lean_set_st_header(o, LEAN_SCALAR_ARRAY, elem_size as u8);
        let a = o.ptr() as *mut SArrayObject;
        (*a).size = size;
        (*a).capacity = capacity;
        o
    }
}

#[inline(always)]
pub unsafe fn lean_sarray_elem_size(o: Obj) -> u32 {
    unsafe { lean_ptr_other(o) }
}

#[inline(always)]
pub unsafe fn lean_sarray_size(o: Obj) -> usize {
    unsafe { (*(o.ptr() as *mut SArrayObject)).size }
}

#[inline(always)]
pub unsafe fn lean_sarray_capacity(o: Obj) -> usize {
    unsafe { (*(o.ptr() as *mut SArrayObject)).capacity }
}

#[inline(always)]
pub unsafe fn lean_sarray_set_size(o: Obj, size: usize) {
    unsafe { (*(o.ptr() as *mut SArrayObject)).size = size }
}

#[inline(always)]
pub unsafe fn lean_sarray_cptr(o: Obj) -> *mut u8 {
    unsafe { ptr::addr_of_mut!((*(o.ptr() as *mut SArrayObject)).data) as *mut u8 }
}

// ---------------------------------------------------------------------------------------------
// Strings
// ---------------------------------------------------------------------------------------------

#[repr(C)]
pub struct StringObject {
    header: Object,
    /// Byte length including the terminating NUL.
    size: usize,
    capacity: usize,
    /// Length in Unicode scalar values.
    length: usize,
    data: [u8; 0],
}

#[inline]
pub unsafe fn lean_alloc_string(size: usize, capacity: usize, len: usize) -> Obj {
    let bytes = capacity.checked_add(size_of::<StringObject>()).unwrap_or_else(|| lean_internal_panic_overflow());
    unsafe {
        let o = lean_alloc_object(bytes);
        lean_set_st_header(o, LEAN_STRING, 0);
        let s = o.ptr() as *mut StringObject;
        (*s).size = size;
        (*s).capacity = capacity;
        (*s).length = len;
        o
    }
}

#[inline(always)]
pub unsafe fn lean_string_size(o: Obj) -> usize {
    unsafe { (*(o.ptr() as *mut StringObject)).size }
}

#[inline(always)]
pub unsafe fn lean_string_capacity(o: Obj) -> usize {
    unsafe { (*(o.ptr() as *mut StringObject)).capacity }
}

#[inline(always)]
pub unsafe fn lean_string_len(o: Obj) -> usize {
    unsafe { (*(o.ptr() as *mut StringObject)).length }
}

#[inline(always)]
pub unsafe fn lean_string_set_size_len(o: Obj, size: usize, len: usize) {
    unsafe {
        (*(o.ptr() as *mut StringObject)).size = size;
        (*(o.ptr() as *mut StringObject)).length = len;
    }
}

#[inline(always)]
pub unsafe fn lean_string_cstr(o: Obj) -> *mut u8 {
    unsafe { ptr::addr_of_mut!((*(o.ptr() as *mut StringObject)).data) as *mut u8 }
}

/// The UTF-8 contents of a string object (without the terminating NUL).
#[inline(always)]
pub unsafe fn lean_string_bytes<'a>(o: Obj) -> &'a [u8] {
    unsafe { std::slice::from_raw_parts(lean_string_cstr(o), lean_string_size(o) - 1) }
}

#[inline(always)]
pub unsafe fn lean_string_str<'a>(o: Obj) -> &'a str {
    unsafe { std::str::from_utf8_unchecked(lean_string_bytes(o)) }
}

/// Creates a string object from valid UTF-8 bytes with `len` scalar values.
pub unsafe fn lean_mk_string_unchecked(s: &[u8], len: usize) -> Obj {
    unsafe {
        let rsz = s.len() + 1;
        let r = lean_alloc_string(rsz, rsz, len);
        ptr::copy_nonoverlapping(s.as_ptr(), lean_string_cstr(r), s.len());
        *lean_string_cstr(r).add(s.len()) = 0;
        r
    }
}

/// Creates a string object from `s`.
pub fn lean_mk_string(s: &str) -> Obj {
    unsafe { lean_mk_string_unchecked(s.as_bytes(), s.chars().count()) }
}

/// Creates a string object from arbitrary bytes, replacing invalid UTF-8 sequences with
/// U+FFFD exactly as Lean's `lean_mk_string_from_bytes` does.
pub fn lean_mk_string_from_bytes(bytes: &[u8]) -> Obj {
    lean_mk_string(&crate::utf8::decode_lossy(bytes))
}

// ---------------------------------------------------------------------------------------------
// Big numbers
// ---------------------------------------------------------------------------------------------

/// Inline 128-bit MPZ object (`Object.other == MPZ_KIND_I128`).
/// Stored as two `u64` words so alignment stays 8 bytes (`PREFIX + 24 = 32` bytes total),
/// avoiding any secondary `BigInt` / `Vec<u32>` heap allocation or destructor.
#[repr(C)]
pub struct MpzI128Object {
    header: Object,
    words: [u64; 2],
}

/// Arbitrary-precision MPZ object (`Object.other == MPZ_KIND_BIG`), used only for values outside `i128`.
#[repr(C)]
pub struct MpzBigObject {
    header: Object,
    value: BigInt,
}

/// Allocates an inline 128-bit MPZ object (`MPZ_KIND_I128`).
#[inline]
pub fn alloc_mpz_i128(value: i128) -> Obj {
    unsafe {
        let o = lean_alloc_small_object(size_of::<MpzI128Object>());
        lean_set_st_header(o, LEAN_MPZ, MPZ_KIND_I128);
        let lo = value as u64;
        let hi = (value >> 64) as u64;
        (*(o.ptr() as *mut MpzI128Object)).words = [lo, hi];
        o
    }
}

/// Allocates a canonical big-number object: inline `i128` whenever it fits, `BigInt` otherwise.
/// Canonical scalar representation (small values as scalars) is the responsibility of numeric primitives.
#[inline]
pub fn alloc_mpz(value: BigInt) -> Obj {
    if let Some(v) = value.to_i128() {
        return alloc_mpz_i128(v);
    }
    alloc_mpz_big_cold(value)
}

#[cold]
#[inline(never)]
fn alloc_mpz_big_cold(value: BigInt) -> Obj {
    unsafe {
        let o = lean_alloc_small_object(size_of::<MpzBigObject>());
        lean_set_st_header(o, LEAN_MPZ, MPZ_KIND_BIG);
        ptr::addr_of_mut!((*(o.ptr() as *mut MpzBigObject)).value).write(value);
        o
    }
}

#[inline(always)]
unsafe fn mpz_i128_unchecked(o: Obj) -> i128 {
    unsafe {
        let [lo, hi] = (*(o.ptr() as *const MpzI128Object)).words;
        (lo as i128) | ((hi as i128) << 64)
    }
}

#[inline(always)]
unsafe fn mpz_big_unchecked<'a>(o: Obj) -> &'a BigInt {
    unsafe { &(*(o.ptr() as *const MpzBigObject)).value }
}

/// Returns the `i128` value if `o` is an inline `MPZ_KIND_I128` object.
#[inline(always)]
pub unsafe fn mpz_as_i128(o: Obj) -> Option<i128> {
    unsafe {
        if lean_ptr_other(o) as u8 == MPZ_KIND_I128 {
            Some(mpz_i128_unchecked(o))
        } else {
            None
        }
    }
}

/// Returns `&BigInt` for an `MPZ_KIND_BIG` object.
#[inline(always)]
pub unsafe fn mpz_big_ref<'a>(o: Obj) -> &'a BigInt {
    debug_assert_eq!(unsafe { lean_ptr_other(o) as u8 }, MPZ_KIND_BIG);
    unsafe { mpz_big_unchecked(o) }
}

/// Converts any MPZ object to an owned `BigInt`.
#[inline]
pub unsafe fn mpz_to_bigint(o: Obj) -> BigInt {
    unsafe {
        if lean_ptr_other(o) as u8 == MPZ_KIND_I128 {
            BigInt::from(mpz_i128_unchecked(o))
        } else {
            mpz_big_unchecked(o).clone()
        }
    }
}

#[inline(always)]
pub unsafe fn mpz_is_negative(o: Obj) -> bool {
    unsafe {
        if lean_ptr_other(o) as u8 == MPZ_KIND_I128 {
            mpz_i128_unchecked(o) < 0
        } else {
            mpz_big_unchecked(o).sign() == Sign::Minus
        }
    }
}

#[inline(always)]
pub unsafe fn mpz_is_positive(o: Obj) -> bool {
    unsafe {
        if lean_ptr_other(o) as u8 == MPZ_KIND_I128 {
            mpz_i128_unchecked(o) > 0
        } else {
            mpz_big_unchecked(o).sign() == Sign::Plus
        }
    }
}

#[inline]
pub unsafe fn mpz_eq(a: Obj, b: Obj) -> bool {
    unsafe {
        if a == b {
            return true;
        }
        let ka = lean_ptr_other(a) as u8;
        if ka != lean_ptr_other(b) as u8 {
            return false;
        }
        if ka == MPZ_KIND_I128 {
            mpz_i128_unchecked(a) == mpz_i128_unchecked(b)
        } else {
            mpz_big_unchecked(a) == mpz_big_unchecked(b)
        }
    }
}

#[inline]
pub unsafe fn mpz_cmp(a: Obj, b: Obj) -> CmpOrdering {
    unsafe {
        if a == b {
            return CmpOrdering::Equal;
        }
        match (lean_ptr_other(a) as u8, lean_ptr_other(b) as u8) {
            (MPZ_KIND_I128, MPZ_KIND_I128) => mpz_i128_unchecked(a).cmp(&mpz_i128_unchecked(b)),
            (MPZ_KIND_I128, MPZ_KIND_BIG) => {
                // Canonical MPZ_KIND_BIG is strictly outside i128.
                if mpz_big_unchecked(b).sign() == Sign::Minus { CmpOrdering::Greater } else { CmpOrdering::Less }
            }
            (MPZ_KIND_BIG, MPZ_KIND_I128) => {
                if mpz_big_unchecked(a).sign() == Sign::Minus { CmpOrdering::Less } else { CmpOrdering::Greater }
            }
            _ => mpz_big_unchecked(a).cmp(mpz_big_unchecked(b)),
        }
    }
}

/// Low 64 bits of the two's-complement representation of an MPZ object.
#[inline]
pub unsafe fn mpz_low_u64(o: Obj) -> u64 {
    unsafe {
        if lean_ptr_other(o) as u8 == MPZ_KIND_I128 {
            (*(o.ptr() as *const MpzI128Object)).words[0]
        } else {
            let v = mpz_big_unchecked(o);
            let low = v.iter_u64_digits().next().unwrap_or(0);
            if v.sign() == Sign::Minus { low.wrapping_neg() } else { low }
        }
    }
}

#[inline]
pub unsafe fn mpz_log2(o: Obj) -> u64 {
    unsafe {
        if lean_ptr_other(o) as u8 == MPZ_KIND_I128 {
            let v = mpz_i128_unchecked(o);
            if v <= 0 { 0 } else { (127 - (v as u128).leading_zeros()) as u64 }
        } else {
            let v = mpz_big_unchecked(o);
            if v.sign() != Sign::Plus { 0 } else { v.bits() - 1 }
        }
    }
}

/// Clones an MPZ object into a fresh heap object (preserving kind).
pub unsafe fn mpz_clone(o: Obj) -> Obj {
    unsafe {
        if lean_ptr_other(o) as u8 == MPZ_KIND_I128 {
            alloc_mpz_i128(mpz_i128_unchecked(o))
        } else {
            alloc_mpz_big_cold(mpz_big_unchecked(o).clone())
        }
    }
}

/// Hash matching Lean's `mpz::hash` (`mpz_get_si` truncated to `u32`).
pub unsafe fn mpz_hash_u32(o: Obj) -> u32 {
    unsafe {
        if lean_ptr_other(o) as u8 == MPZ_KIND_I128 {
            let v = mpz_i128_unchecked(o);
            let mag = v.unsigned_abs();
            let low = mag as u64;
            let si: i64 = if v < 0 {
                -1 - (low.wrapping_sub(1) & i64::MAX as u64) as i64
            } else {
                (low & i64::MAX as u64) as i64
            };
            si as u32
        } else {
            let v = mpz_big_unchecked(o);
            let low = v.iter_u64_digits().next().unwrap_or(0);
            let si: i64 = match v.sign() {
                Sign::Minus => -1 - (low.wrapping_sub(1) & i64::MAX as u64) as i64,
                _ => (low & i64::MAX as u64) as i64,
            };
            si as u32
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Thunks and references
// ---------------------------------------------------------------------------------------------

#[repr(C)]
pub struct ThunkObject {
    header: Object,
    pub(crate) value: AtomicObj,
    pub(crate) closure: AtomicObj,
}

#[repr(C)]
pub struct RefObject {
    header: Object,
    pub(crate) value: Obj,
}

pub unsafe fn lean_ref_value_ptr(o: Obj) -> *mut Obj {
    unsafe { ptr::addr_of_mut!((*(o.ptr() as *mut RefObject)).value) }
}

pub unsafe fn lean_thunk_ptr(o: Obj) -> *mut ThunkObject {
    o.ptr() as *mut ThunkObject
}

pub unsafe fn alloc_ref(value: Obj) -> Obj {
    unsafe {
        let o = lean_alloc_small_object(size_of::<RefObject>());
        lean_set_st_header(o, LEAN_REF, 0);
        (*(o.ptr() as *mut RefObject)).value = value;
        o
    }
}

pub unsafe fn alloc_thunk(value: Obj, closure: Obj) -> Obj {
    unsafe {
        let o = lean_alloc_small_object(size_of::<ThunkObject>());
        lean_set_st_header(o, LEAN_THUNK, 0);
        let t = o.ptr() as *mut ThunkObject;
        ptr::addr_of_mut!((*t).value).write(AtomicObj::new(value));
        ptr::addr_of_mut!((*t).closure).write(AtomicObj::new(closure));
        o
    }
}

// ---------------------------------------------------------------------------------------------
// External objects
// ---------------------------------------------------------------------------------------------

/// The class of an external object: how to finalize its data and visit the Lean objects it
/// references.
pub struct ExternalClass {
    pub finalize: unsafe fn(*mut ()),
    pub for_each: unsafe fn(*mut (), &mut dyn FnMut(Obj)),
}

#[repr(C)]
pub struct ExternalObject {
    header: Object,
    class: *const ExternalClass,
    data: *mut (),
}

pub unsafe fn lean_alloc_external(class: &'static ExternalClass, data: *mut ()) -> Obj {
    unsafe {
        let o = lean_alloc_small_object(size_of::<ExternalObject>());
        lean_set_st_header(o, LEAN_EXTERNAL, 0);
        let e = o.ptr() as *mut ExternalObject;
        (*e).class = class;
        (*e).data = data;
        o
    }
}

pub unsafe fn lean_get_external_class(o: Obj) -> *const ExternalClass {
    unsafe { (*(o.ptr() as *mut ExternalObject)).class }
}

pub unsafe fn lean_get_external_data(o: Obj) -> *mut () {
    unsafe { (*(o.ptr() as *mut ExternalObject)).data }
}

/// Allocates a raw object for runtime-internal structures (tasks, promises), with `tag`.
pub unsafe fn alloc_raw(size: usize, tag: u8) -> Obj {
    unsafe {
        let o = lean_alloc_object(size);
        lean_set_st_header(o, tag, 0);
        o
    }
}

/// Releases the memory of a runtime-internal object without inspecting its tag.
pub unsafe fn dealloc_raw(o: Obj) {
    unsafe { dealloc_object(o) }
}

// ---------------------------------------------------------------------------------------------
// Boxing
// ---------------------------------------------------------------------------------------------

#[inline(always)]
pub unsafe fn lean_box_uint32(v: u32) -> Obj {
    // `Obj` is always 64 bits wide, so every `u32` fits in a tagged scalar without allocation.
    lean_box_u64(v as u64)
}

#[inline(always)]
pub unsafe fn lean_unbox_uint32(o: Obj) -> u32 {
    lean_unbox_u64(o) as u32
}

#[inline(always)]
pub unsafe fn lean_box_uint64(v: u64) -> Obj {
    unsafe {
        let r = lean_alloc_ctor(0, 0, 8);
        lean_ctor_set_uint64(r, 0, v);
        r
    }
}

#[inline(always)]
pub unsafe fn lean_unbox_uint64(o: Obj) -> u64 {
    unsafe { lean_ctor_get_uint64(o, 0) }
}

#[inline(always)]
pub unsafe fn lean_box_usize(v: usize) -> Obj {
    unsafe {
        let r = lean_alloc_ctor(0, 0, size_of::<usize>());
        lean_ctor_set_usize(r, 0, v);
        r
    }
}

#[inline(always)]
pub unsafe fn lean_unbox_usize(o: Obj) -> usize {
    unsafe { lean_ctor_get_usize(o, 0) }
}

#[inline(always)]
pub unsafe fn lean_box_float(v: f64) -> Obj {
    unsafe {
        let r = lean_alloc_ctor(0, 0, 8);
        lean_ctor_set_float(r, 0, v);
        r
    }
}

#[inline(always)]
pub unsafe fn lean_unbox_float(o: Obj) -> f64 {
    unsafe { lean_ctor_get_float(o, 0) }
}

#[inline(always)]
pub unsafe fn lean_box_float32(v: f32) -> Obj {
    unsafe {
        let r = lean_alloc_ctor(0, 0, 4);
        lean_ctor_set_float32(r, 0, v);
        r
    }
}

#[inline(always)]
pub unsafe fn lean_unbox_float32(o: Obj) -> f32 {
    unsafe { lean_ctor_get_float32(o, 0) }
}

// ---------------------------------------------------------------------------------------------
// Option
// ---------------------------------------------------------------------------------------------

/// `Option.none`.
#[inline(always)]
pub fn lean_mk_option_none() -> Obj {
    lean_box(0)
}

/// `Option.some v`, consuming `v`.
#[inline(always)]
pub unsafe fn lean_mk_option_some(v: Obj) -> Obj {
    unsafe {
        let r = lean_alloc_ctor(1, 1, 0);
        lean_ctor_set(r, 0, v);
        r
    }
}

// ---------------------------------------------------------------------------------------------
// IO results
// ---------------------------------------------------------------------------------------------

#[inline(always)]
pub unsafe fn lean_io_result_mk_ok(a: Obj) -> Obj {
    unsafe {
        let r = lean_alloc_ctor(0, 1, 0);
        lean_ctor_set(r, 0, a);
        r
    }
}

#[inline(always)]
pub unsafe fn lean_io_result_mk_error(e: Obj) -> Obj {
    unsafe {
        let r = lean_alloc_ctor(1, 1, 0);
        lean_ctor_set(r, 0, e);
        r
    }
}

#[inline(always)]
pub unsafe fn lean_io_result_is_ok(r: Obj) -> bool {
    unsafe { lean_ptr_tag(r) == 0 }
}

#[inline(always)]
pub unsafe fn lean_io_result_is_error(r: Obj) -> bool {
    unsafe { lean_ptr_tag(r) == 1 }
}

#[inline(always)]
pub unsafe fn lean_io_result_get_value(r: Obj) -> Obj {
    unsafe { lean_ctor_get(r, 0) }
}

#[inline(always)]
pub unsafe fn lean_io_result_get_error(r: Obj) -> Obj {
    unsafe { lean_ctor_get(r, 0) }
}

#[inline(always)]
pub unsafe fn lean_io_result_take_value(r: Obj) -> Obj {
    unsafe {
        let v = lean_ctor_get(r, 0);
        lean_inc(v);
        lean_dec(r);
        v
    }
}

// ---------------------------------------------------------------------------------------------
// Internal panics
// ---------------------------------------------------------------------------------------------

/// Reports a violated runtime invariant and terminates the process, as Lean's runtime does.
#[cold]
pub fn lean_internal_panic(msg: &str) -> ! {
    use std::io::Write;
    let _ = writeln!(std::io::stderr(), "INTERNAL PANIC: {msg}");
    if std::env::var_os("LEAN_ABORT_ON_PANIC").is_some() {
        std::process::abort();
    }
    std::process::exit(1)
}

#[cold]
pub fn lean_internal_panic_out_of_memory() -> ! {
    lean_internal_panic("out of memory")
}

#[cold]
pub fn lean_internal_panic_unreachable() -> ! {
    lean_internal_panic("unreachable code has been reached")
}

#[cold]
pub fn lean_internal_panic_rc_overflow() -> ! {
    lean_internal_panic("reference counter overflowed")
}

#[cold]
pub fn lean_internal_panic_overflow() -> ! {
    lean_internal_panic("integer overflow in runtime computation")
}
