//! 对象池模块
//!
//! 实现高性能对象池，用于减少频繁创建对象的堆分配开销。
//!
//! # 设计原则
//!
//! - **零分配热路径**: 从池中获取对象不需要堆分配
//! - **线程安全**: 使用无锁数据结构支持并发访问
//! - **自动回收**: 通过 RAII 模式自动归还对象
//! - **容量限制**: 防止内存无限增长
//!
//! # Requirements
//!
//! - F009: 内存安全保证
//! - F010: 性能优化（内存池和对象重用）

use crossbeam_channel::{bounded, Receiver, Sender, TryRecvError};
use std::ops::{Deref, DerefMut};

/// 对象池
///
/// 使用无锁队列实现的高性能对象池，支持并发获取和归还对象。
///
/// # 类型参数
///
/// * `T` - 池中对象的类型，必须实现 `Default + Send + Resettable`
///
/// # 示例
///
/// ```rust,ignore
/// use log4r::util::pool::Pool;
///
/// // 创建一个容量为 100 的 String 池
/// let pool: Pool<String> = Pool::new(100);
///
/// // 获取一个对象
/// let mut s = pool.get();
/// s.push_str("Hello");
///
/// // 对象在 drop 时自动归还到池中
/// drop(s);
/// ```
pub struct Pool<T: Default + Send + Resettable> {
    /// 发送端（归还对象）
    sender: Sender<T>,
    /// 接收端（获取对象）
    receiver: Receiver<T>,
    /// 池容量
    capacity: usize,
}

impl<T: Default + Send + Resettable> Pool<T> {
    /// 创建一个新的对象池
    ///
    /// # 参数
    ///
    /// * `capacity` - 池的最大容量
    ///
    /// # 示例
    ///
    /// ```rust,ignore
    /// let pool: Pool<Vec<u8>> = Pool::new(50);
    /// ```
    pub fn new(capacity: usize) -> Self {
        let (sender, receiver) = bounded(capacity);
        Self {
            sender,
            receiver,
            capacity,
        }
    }

    /// 从池中获取一个对象
    ///
    /// 如果池中有可用对象，则返回池中的对象；
    /// 否则创建一个新对象。
    ///
    /// # 返回值
    ///
    /// 返回一个 `Pooled<T>` 智能指针，对象在 drop 时自动归还到池中。
    #[inline]
    pub fn get(&self) -> Pooled<T> {
        let value = match self.receiver.try_recv() {
            Ok(mut v) => {
                // 重置对象状态，保留已分配的容量
                v.reset();
                v
            }
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => T::default(),
        };

        Pooled {
            value: Some(value),
            sender: self.sender.clone(),
        }
    }

    /// 获取池中当前可用对象数量
    #[inline]
    pub fn available(&self) -> usize {
        self.receiver.len()
    }

    /// 获取池容量
    #[inline]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// 预热池（预先创建对象）
    ///
    /// 预先创建指定数量的对象放入池中，减少首次使用时的分配开销。
    ///
    /// # 参数
    ///
    /// * `count` - 要预创建的对象数量
    pub fn warm_up(&self, count: usize) {
        let count = count.min(self.capacity);
        for _ in 0..count {
            let _ = self.sender.try_send(T::default());
        }
    }
}

/// 可重置的对象 trait
///
/// 实现此 trait 的类型可以在归还到池中时被重置。
pub trait Resettable {
    /// 重置对象状态，保留已分配的容量
    fn reset(&mut self);
}

impl Resettable for String {
    #[inline]
    fn reset(&mut self) {
        self.clear();
    }
}

impl<T> Resettable for Vec<T> {
    #[inline]
    fn reset(&mut self) {
        self.clear();
    }
}

/// 池化对象智能指针
///
/// 包装从池中获取的对象，在 drop 时自动归还到池中。
///
/// # 类型参数
///
/// * `T` - 对象类型
pub struct Pooled<T: Default + Send + Resettable> {
    /// 包装的值
    value: Option<T>,
    /// 归还通道
    sender: Sender<T>,
}

impl<T: Default + Send + Resettable> Deref for Pooled<T> {
    type Target = T;

    #[inline]
    fn deref(&self) -> &Self::Target {
        self.value.as_ref().unwrap()
    }
}

impl<T: Default + Send + Resettable> DerefMut for Pooled<T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.value.as_mut().unwrap()
    }
}

impl<T: Default + Send + Resettable> Drop for Pooled<T> {
    fn drop(&mut self) {
        if let Some(value) = self.value.take() {
            // 尝试归还到池中，如果池已满则丢弃
            let _ = self.sender.try_send(value);
        }
    }
}

impl<T: Default + Send + Resettable> Pooled<T> {
    /// 获取内部值的引用
    #[inline]
    pub fn inner(&self) -> &T {
        self.value.as_ref().unwrap()
    }

    /// 获取内部值的可变引用
    #[inline]
    pub fn inner_mut(&mut self) -> &mut T {
        self.value.as_mut().unwrap()
    }

    /// 消费智能指针，返回内部值（不归还到池中）
    #[inline]
    pub fn into_inner(mut self) -> T {
        self.value.take().unwrap()
    }
}

// ============================================================================
// 特化的池类型
// ============================================================================

/// String 池
///
/// 专门用于 String 的对象池，获取时会清空内容但保留容量。
pub type StringPool = Pool<String>;

impl StringPool {
    /// 创建一个预分配容量的 String 池
    ///
    /// # 参数
    ///
    /// * `pool_capacity` - 池的最大容量
    /// * `string_capacity` - 每个 String 的预分配容量
    pub fn with_string_capacity(pool_capacity: usize, string_capacity: usize) -> Self {
        let pool = Self::new(pool_capacity);
        // 预热池并设置每个 String 的容量
        for _ in 0..pool_capacity.min(16) {
            // 预热一部分
            let _ = pool.sender.try_send(String::with_capacity(string_capacity));
        }
        pool
    }
}

/// 获取池化的 String 并清空内容
pub trait PooledStringExt {
    /// 清空内容但保留容量
    fn clear_and_get(&self) -> Pooled<String>;
}

impl PooledStringExt for StringPool {
    #[inline]
    fn clear_and_get(&self) -> Pooled<String> {
        let mut pooled = self.get();
        pooled.clear();
        pooled
    }
}

/// `Vec<u8>` 池
///
/// 专门用于字节缓冲区的对象池。
pub type ByteBufferPool = Pool<Vec<u8>>;

impl ByteBufferPool {
    /// 创建一个预分配容量的字节缓冲区池
    ///
    /// # 参数
    ///
    /// * `pool_capacity` - 池的最大容量
    /// * `buffer_capacity` - 每个缓冲区的预分配容量
    pub fn with_buffer_capacity(pool_capacity: usize, buffer_capacity: usize) -> Self {
        let pool = Self::new(pool_capacity);
        // 预热池并设置每个缓冲区的容量
        for _ in 0..pool_capacity.min(16) {
            let _ = pool.sender.try_send(Vec::with_capacity(buffer_capacity));
        }
        pool
    }
}

/// 获取池化的 `Vec<u8>` 并清空内容
pub trait PooledBufferExt {
    /// 清空内容但保留容量
    fn clear_and_get(&self) -> Pooled<Vec<u8>>;
}

impl PooledBufferExt for ByteBufferPool {
    #[inline]
    fn clear_and_get(&self) -> Pooled<Vec<u8>> {
        let mut pooled = self.get();
        pooled.clear();
        pooled
    }
}

// ============================================================================
// 全局池实例
// ============================================================================

use std::sync::OnceLock;

/// 全局 String 池
static GLOBAL_STRING_POOL: OnceLock<StringPool> = OnceLock::new();

/// 全局字节缓冲区池
static GLOBAL_BUFFER_POOL: OnceLock<ByteBufferPool> = OnceLock::new();

/// 获取全局 String 池
///
/// 首次调用时初始化，容量为 256，每个 String 预分配 256 字节。
#[inline]
pub fn global_string_pool() -> &'static StringPool {
    GLOBAL_STRING_POOL.get_or_init(|| StringPool::with_string_capacity(256, 256))
}

/// 获取全局字节缓冲区池
///
/// 首次调用时初始化，容量为 128，每个缓冲区预分配 4KB。
#[inline]
pub fn global_buffer_pool() -> &'static ByteBufferPool {
    GLOBAL_BUFFER_POOL.get_or_init(|| ByteBufferPool::with_buffer_capacity(128, 4096))
}

/// 从全局池获取一个 String
#[inline]
pub fn pooled_string() -> Pooled<String> {
    global_string_pool().get()
}

/// 从全局池获取一个字节缓冲区
#[inline]
pub fn pooled_buffer() -> Pooled<Vec<u8>> {
    global_buffer_pool().get()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pool_basic() {
        let pool: Pool<String> = Pool::new(10);

        // 获取对象
        let mut s1 = pool.get();
        s1.push_str("hello");
        assert_eq!(&*s1, "hello");

        // 归还对象
        drop(s1);
        assert_eq!(pool.available(), 1);

        // 再次获取（应该复用）
        let s2 = pool.get();
        // String 被清空但容量保留
        assert!(s2.is_empty());
    }

    #[test]
    fn test_pool_capacity() {
        let pool: Pool<String> = Pool::new(2);

        // 获取 3 个对象
        let s1 = pool.get();
        let s2 = pool.get();
        let s3 = pool.get();

        // 归还 3 个对象，但池只能容纳 2 个
        drop(s1);
        drop(s2);
        drop(s3);

        assert_eq!(pool.available(), 2);
    }

    #[test]
    fn test_pool_warm_up() {
        let pool: Pool<String> = Pool::new(10);
        assert_eq!(pool.available(), 0);

        pool.warm_up(5);
        assert_eq!(pool.available(), 5);

        // 超过容量的预热
        pool.warm_up(20);
        assert_eq!(pool.available(), 10);
    }

    #[test]
    fn test_pooled_into_inner() {
        let pool: Pool<String> = Pool::new(10);

        let mut s = pool.get();
        s.push_str("test");

        // 消费智能指针，不归还到池中
        let inner = s.into_inner();
        assert_eq!(inner, "test");
        assert_eq!(pool.available(), 0);
    }

    #[test]
    fn test_string_pool_with_capacity() {
        let pool = StringPool::with_string_capacity(10, 100);

        // 获取的 String 应该有预分配的容量
        let s = pool.get();
        assert!(s.capacity() >= 100);
    }

    #[test]
    fn test_buffer_pool_with_capacity() {
        let pool = ByteBufferPool::with_buffer_capacity(10, 1024);

        let buf = pool.get();
        assert!(buf.capacity() >= 1024);
    }

    #[test]
    fn test_global_pools() {
        // 测试全局池可以正常工作
        let s = pooled_string();
        assert!(s.is_empty());

        let buf = pooled_buffer();
        assert!(buf.is_empty());
    }

    #[test]
    fn test_pooled_deref() {
        let pool: Pool<String> = Pool::new(10);
        let mut s = pool.get();

        // 测试 Deref
        s.push_str("hello");
        assert_eq!(s.len(), 5);

        // 测试 DerefMut
        s.push_str(" world");
        assert_eq!(&*s, "hello world");
    }

    #[test]
    fn test_concurrent_access() {
        use std::sync::Arc;
        use std::thread;

        let pool = Arc::new(Pool::<String>::new(100));
        let mut handles = vec![];

        for _ in 0..10 {
            let pool = Arc::clone(&pool);
            handles.push(thread::spawn(move || {
                for _ in 0..100 {
                    let mut s = pool.get();
                    s.push_str("test");
                    // 自动归还
                }
            }));
        }

        for handle in handles {
            handle.join().unwrap();
        }

        // 池应该有一些可用对象
        assert!(pool.available() > 0);
    }
}
