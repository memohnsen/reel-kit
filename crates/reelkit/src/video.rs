//! fframes glue: a `Video` whose single scene renders `Plan::nodes_at`.

use crate::affine::Affine;
use crate::plan::Plan;
use crate::svg::SvgWriter;
use fframes::{AudioMap, Color, Duration, FFramesContext, Frame, Overlap, Scene, Scenes, Svgr, Video};

pub const WIDTH: usize = 1080;
pub const HEIGHT: usize = 1920;

pub struct ReelScene<'p> {
    plan: &'p Plan,
}

impl std::fmt::Debug for ReelScene<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReelScene").field("slug", &self.plan.spec.slug).finish()
    }
}

impl Scene for ReelScene<'_> {
    fn duration(&self) -> Duration<'_> {
        Duration::Frames(self.plan.frames)
    }

    fn overlap(&self) -> Overlap {
        Overlap::None
    }

    fn render_frame<'a>(&'a self, frame: Frame, ctx: &FFramesContext<'a, '_>) -> Svgr<'a> {
        let nodes = self.plan.nodes_at(frame.global_index);
        let mut writer = SvgWriter::new(&self.plan.fonts.family, &self.plan.media);
        let parts = writer.nodes(&nodes, Affine::IDENTITY, &frame, ctx);
        fframes::svgr!(<g>{parts}</g>)
    }
}

pub struct ReelVideo<'p> {
    scene: ReelScene<'p>,
}

impl<'p> ReelVideo<'p> {
    pub fn new(plan: &'p Plan) -> Self {
        ReelVideo { scene: ReelScene { plan } }
    }
}

impl std::fmt::Debug for ReelVideo<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReelVideo").finish()
    }
}

impl Video for ReelVideo<'_> {
    const FPS: usize = 30;
    const WIDTH: usize = WIDTH;
    const HEIGHT: usize = HEIGHT;
    const BACKGROUND_COLOR: Color = Color::BLACK;

    fn duration(&self) -> Duration<'_> {
        Duration::Auto
    }

    fn audio(&self) -> AudioMap<'_> {
        AudioMap::none()
    }

    fn define_scenes(&self) -> Scenes<'_> {
        Scenes::from(vec![&self.scene as &dyn Scene])
    }

    fn render_frame<'a>(&'a self, frame: Frame, ctx: &FFramesContext<'a, '_>) -> Svgr<'a> {
        fframes::svgr!(
            <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1080 1920" width={WIDTH} height={HEIGHT}>
                {ctx.render_scenes(&frame)}
            </svg>
        )
    }
}
