use std::sync::OnceLock;

pub trait Wide: Copy {
    type V: Copy;
    unsafe fn load(from: *const f32) -> Self::V;
    unsafe fn store(to: *mut f32, v: Self::V);
    unsafe fn same(v: f32) -> Self::V;
    unsafe fn add(a: Self::V, b: Self::V, sum: Self::V) -> Self::V;
}

#[derive(Clone, Copy)]
struct Plain;

impl Wide for Plain {
    type V = [f32; 8];
    #[inline(always)]
    unsafe fn load(from: *const f32) -> [f32; 8] {
        *(from as *const [f32; 8])
    }
    #[inline(always)]
    unsafe fn store(to: *mut f32, v: [f32; 8]) {
        *(to as *mut [f32; 8]) = v
    }
    #[inline(always)]
    unsafe fn same(v: f32) -> [f32; 8] {
        [v; 8]
    }
    #[inline(always)]
    unsafe fn add(a: [f32; 8], b: [f32; 8], mut sum: [f32; 8]) -> [f32; 8] {
        for n in 0..8 {
            sum[n] = if cfg!(target_arch = "aarch64") { a[n].mul_add(b[n], sum[n]) } else { a[n] * b[n] + sum[n] };
        }
        sum
    }
}

#[cfg(target_arch = "x86_64")]
mod quick {
    use super::Wide;
    use std::arch::x86_64::*;

    #[derive(Clone, Copy)]
    pub struct Quick;

    impl Wide for Quick {
        type V = __m256;
        #[inline(always)]
        unsafe fn load(from: *const f32) -> __m256 {
            _mm256_loadu_ps(from)
        }
        #[inline(always)]
        unsafe fn store(to: *mut f32, v: __m256) {
            _mm256_storeu_ps(to, v)
        }
        #[inline(always)]
        unsafe fn same(v: f32) -> __m256 {
            _mm256_set1_ps(v)
        }
        #[inline(always)]
        unsafe fn add(a: __m256, b: __m256, sum: __m256) -> __m256 {
            _mm256_fmadd_ps(a, b, sum)
        }
    }
}

pub struct Job<'a> {
    pub x: *const f32,
    pub runs: &'a [usize],
    pub run: usize,
    pub step: usize,
    pub kernel: *const f32,
    pub from: *const f32,
    pub from_gap: usize,
    pub out: *mut f32,
    pub gap: usize,
}

#[inline(always)]
unsafe fn tile<W: Wide, const P: usize, const L: usize>(job: &Job) {
    let mut sum = [[W::same(0.0); L]; P];
    for p in 0..P {
        for l in 0..L {
            sum[p][l] = W::load(job.from.add(p * job.from_gap + 8 * l));
        }
    }
    let mut kernel = job.kernel;
    for &start in job.runs {
        let x = job.x.add(start);
        for n in 0..job.run {
            for p in 0..P {
                let v = W::same(*x.add(p * job.step + n));
                for l in 0..L {
                    sum[p][l] = W::add(v, W::load(kernel.add(8 * l)), sum[p][l]);
                }
            }
            kernel = kernel.add(8 * L);
        }
    }
    for p in 0..P {
        for l in 0..L {
            W::store(job.out.add(p * job.gap + 8 * l), sum[p][l]);
        }
    }
}

#[inline(always)]
unsafe fn choose<W: Wide>(job: &Job, many: usize) {
    match many {
        1 => tile::<W, 1, 2>(job),
        2 => tile::<W, 2, 2>(job),
        3 => tile::<W, 3, 2>(job),
        4 => tile::<W, 4, 2>(job),
        5 => tile::<W, 5, 2>(job),
        6 => tile::<W, 6, 2>(job),
        _ => tile::<W, 1, 8>(job),
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
unsafe fn quick_choose(job: &Job, many: usize) {
    choose::<quick::Quick>(job, many)
}

pub fn quick() -> bool {
    static KNOWN: OnceLock<bool> = OnceLock::new();
    *KNOWN.get_or_init(|| {
        #[cfg(target_arch = "x86_64")]
        return is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") && std::env::var_os("KASHF_PLAIN").is_none();
        #[cfg(not(target_arch = "x86_64"))]
        false
    })
}

pub const LONG: usize = 7;

pub unsafe fn work(job: &Job, many: usize) {
    #[cfg(target_arch = "x86_64")]
    if quick() {
        return quick_choose(job, many);
    }
    choose::<Plain>(job, many)
}

#[macro_export]
macro_rules! fast {
    ($name:ident, $inner:ident, ($($arg:ident: $kind:ty),*)) => {
        fn $name($($arg: $kind),*) {
            #[cfg(target_arch = "x86_64")]
            {
                #[target_feature(enable = "avx2,fma")]
                unsafe fn wide($($arg: $kind),*) {
                    $inner($($arg),*)
                }
                if $crate::tile::quick() {
                    return unsafe { wide($($arg),*) };
                }
            }
            $inner($($arg),*)
        }
    };
}
