use umi_pdm::pdm20::Pdm20;

#[derive(clap::Parser)]
pub struct Cmd {}

impl Cmd {
    pub async fn run(self, pdm: Pdm20) -> anyhow::Result<()> {
        loop {
            let reading = pdm.bus_voltage().await?;
            println!("{:.03} V", reading);
        }
    }
}
