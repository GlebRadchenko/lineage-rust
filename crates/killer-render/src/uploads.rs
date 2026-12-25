//! The buffer writes of one frame.
//!
//! `Queue::write_buffer` takes a new buffer from the device for each call. A frame in a town makes some 170 of them,
//! most for a single material or camera. Here they share one mapped block, which the next frames use again. A browser
//! copies the bytes to its GPU process itself, so there they stay calls of the queue.

#[cfg(not(target_arch = "wasm32"))]
use std::cell::RefCell;

/// What one frame can write through its block. A town with 200 characters needs 1.5 MB.
#[cfg(not(target_arch = "wasm32"))]
const BLOCK: u64 = 2 << 20;

pub struct Uploads {
    queue: wgpu::Queue,
    #[cfg(not(target_arch = "wasm32"))]
    device: wgpu::Device,
    #[cfg(not(target_arch = "wasm32"))]
    block: RefCell<Block>,
}

#[cfg(not(target_arch = "wasm32"))]
struct Block {
    belt: wgpu::util::StagingBelt,
    used: u64,
    copies: Option<wgpu::CommandEncoder>,
}

#[cfg(target_arch = "wasm32")]
impl Uploads {
    pub fn new(_: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        Self { queue: queue.clone() }
    }

    pub fn write(&self, target: &wgpu::Buffer, offset: u64, bytes: &[u8]) {
        self.queue.write_buffer(target, offset, bytes);
    }

    pub fn finish(&self) {}
}

#[cfg(not(target_arch = "wasm32"))]
impl Uploads {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let belt = wgpu::util::StagingBelt::new(device.clone(), BLOCK);
        let block = RefCell::new(Block { belt, used: 0, copies: None });
        Self { queue: queue.clone(), device: device.clone(), block }
    }

    /// The writes reach the GPU in their order, at `finish`. A buffer written here must not be written through the
    /// queue in between.
    pub fn write(&self, target: &wgpu::Buffer, offset: u64, bytes: &[u8]) {
        let Some(size) = wgpu::BufferSize::new(bytes.len() as u64) else { return };
        let Block { belt, used, copies } = &mut *self.block.borrow_mut();
        let copies = copies.get_or_insert_with(|| self.device.create_command_encoder(&Default::default()));
        let end = used.next_multiple_of(wgpu::MAP_ALIGNMENT) + size.get();
        if end <= BLOCK {
            *used = end;
            belt.write_buffer(copies, target, offset, size).copy_from_slice(bytes);
        } else {
            // The belt keeps every block it ever made, so what does not fit gets a buffer for this frame only.
            use wgpu::util::DeviceExt;
            let usage = wgpu::BufferUsages::COPY_SRC;
            let own = wgpu::util::BufferInitDescriptor { label: Some("large upload"), contents: bytes, usage };
            copies.copy_buffer_to_buffer(&self.device.create_buffer_init(&own), 0, target, offset, size.get());
        }
    }

    /// Submits the writes, before the commands that read them.
    pub fn finish(&self) {
        let Block { belt, used, copies } = &mut *self.block.borrow_mut();
        let Some(copies) = copies.take() else { return };
        *used = 0;
        belt.finish_and_recall_on_submit(&copies);
        self.queue.submit([copies.finish()]);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn writes_of_any_size_reach_the_buffer_in_their_order() {
        let instance = crate::adapter::instance();
        let Ok(adapter) = pollster::block_on(crate::adapter::request(&instance, None)) else { return };
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let size = BLOCK + 4096;
        let buffer = |usage| device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage, mapped_at_creation: false });
        let target = buffer(wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC);
        let readback = buffer(wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ);
        let uploads = Uploads::new(&device, &queue);
        let mut wanted = vec![0; size as usize];
        for frame in 1..5u8 {
            // Small, larger than the block, small on top of that, and one that no longer fits beside the others.
            let writes = [(0, 64), (0, size), (256, 12), (1024, 4), (4096, BLOCK - 64), (8, 4)];
            for (value, (offset, length)) in (frame * 10..).zip(writes) {
                let bytes = vec![value; length as usize];
                uploads.write(&target, offset, &bytes);
                wanted[offset as usize..(offset + length) as usize].copy_from_slice(&bytes);
            }
            uploads.finish();
            let mut encoder = device.create_command_encoder(&Default::default());
            encoder.copy_buffer_to_buffer(&target, 0, &readback, 0, size);
            queue.submit([encoder.finish()]);
            readback.slice(..).map_async(wgpu::MapMode::Read, |result| result.unwrap());
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            assert!(readback.slice(..).get_mapped_range().unwrap()[..] == wanted[..], "frame {frame}");
            readback.unmap();
        }
        // The GPU was done with each frame before the next one, so all of them wrote through the same block.
        uploads.write(&target, 0, &[0; 4]);
        let belt = format!("{:?}", uploads.block.borrow().belt);
        assert!(belt.contains("active_chunks: 1, closed_chunks: 0, free_chunks: 0"), "{belt}");
    }
}
