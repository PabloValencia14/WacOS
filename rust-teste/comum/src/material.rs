//! Os materiais do Liquid Glass num lugar só: a tinta, o raio, a força do fosco e o contorno de cada tipo de
//! superfície. O Shell passa a tinta e o raio ao backdrop; os apps usam a mesma tabela nos controles (kit.rs).
//! Só vale no Tahoe e no Golden Gate: Sequoia e Leopard continuam com o desenho próprio.
use crate::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Material {
    /// menus e listas suspensas
    Menu,
    /// painéis pequenos da barra de menus (Wi-Fi, Som, Bateria, Tempo, Foco)
    Popover,
    /// painéis grandes com texto (Sobre, Novidades, Progresso)
    Painel,
    /// avisos passageiros por cima de tudo (volume, seletor de apps)
    Hud,
    /// a Ilha com o fundo de vidro: escura nos dois modos (o notch é sólido e não usa vidro)
    Ilha,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Receita {
    pub tinta: Cor,
    pub raio: f32,
    /// desfoque mínimo do vidro real (px)
    pub fosco: f32,
}

pub fn receita(m: Material, escuro: bool) -> Receita {
    let (claro_a, escuro_a, raio, fosco) = match m {
        Material::Menu => (0.60, 0.56, 14.0, 18.0),
        Material::Popover => (0.60, 0.58, 16.0, 18.0),
        Material::Painel => (0.62, 0.66, 22.0, 28.0),
        Material::Hud => (0.46, 0.44, 24.0, 16.0),
        Material::Ilha => (0.52, 0.52, 28.0, 16.0),
    };
    let tinta = if m == Material::Ilha {
        col(0.045, 0.045, 0.055, escuro_a)
    } else if escuro {
        col(0.12, 0.12, 0.13, escuro_a)
    } else {
        col(0.96, 0.96, 0.97, claro_a)
    };
    Receita { tinta, raio, fosco }
}

/// raio concêntrico: a peça de dentro acompanha a curva da de fora, a `folga` de distância
pub fn raio_interno(fora: f32, folga: f32) -> f32 {
    (fora - folga).max(6.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    const TODOS: [Material; 5] = [Material::Menu, Material::Popover, Material::Painel, Material::Hud, Material::Ilha];

    #[test]
    fn every_material_is_translucent_glass() {
        for m in TODOS {
            for escuro in [false, true] {
                let r = receita(m, escuro);
                assert!((0.3..0.8).contains(&r.tinta.a), "{m:?}");
                assert!(r.raio >= 12.0 && r.fosco > 0.0, "{m:?}");
            }
        }
    }
    #[test]
    fn island_stays_dark_in_light_mode() {
        assert_eq!(receita(Material::Ilha, false), receita(Material::Ilha, true));
        assert!(receita(Material::Ilha, false).tinta.r < 0.1);
    }
    #[test]
    fn inner_radius_is_concentric() {
        assert_eq!(raio_interno(28.0, 12.0), 16.0);
        assert_eq!(raio_interno(8.0, 12.0), 6.0);
    }
}
