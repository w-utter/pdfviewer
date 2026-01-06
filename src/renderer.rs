// shared textures between egui ctx
use egui_wgpu::wgpu;

pub fn render_pixmap(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    // data from haryo::pixmap
    width: u16,
    height: u16,
    data_bytes: &[u8],
                     ) -> wgpu::Texture {
    let size = wgpu::Extent3d {
        width: width as _,
        height: height as _,
        depth_or_array_layers: 1,
    };

    let texture = device.create_texture(&wgpu::TextureDescriptor {
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        label: None,
        view_formats: &[wgpu::TextureFormat::Rgba8Unorm],
    });

    let origin = wgpu::Origin3d::ZERO;

    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin,
            aspect: wgpu::TextureAspect::All,
        },
        data_bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4 * (width as u32)),
            rows_per_image: Some(height as _),
        },
        size,
    );

    //FIXME: 
    //  textures themselves should be stored in the global_state
    //  the texture view then needs to be registered per egui instance
    //  thus the lookup would be like if let Some(view) = ... {} else if let Some(texture) =
    //  ... else create the texture and update the textureview

    texture
}
