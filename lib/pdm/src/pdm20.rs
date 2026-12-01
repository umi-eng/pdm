use ::umi_pdm_messages::OutputState;
use ::umi_pdm_messages::pdm20::AnalogInputs;
use ::umi_pdm_messages::pdm20::Configure;
use ::umi_pdm_messages::pdm20::ConfigureMuxM0;
use ::umi_pdm_messages::pdm20::ConfigureMuxM2;
use ::umi_pdm_messages::pdm20::Control;
use ::umi_pdm_messages::pdm20::ControlMuxM0;
use ::umi_pdm_messages::pdm20::CurrentSense;
use ::umi_pdm_messages::pdm20::CurrentSenseMuxIndex;
use ::umi_pdm_messages::pdm20::Power;
use ::umi_pdm_messages::pdm20::pgn;
use ::umi_pdm_messages::pdm20::slot;
use embedded_can::Frame;
use embedded_can::Id;
use saelient::PduFormat;
use saelient::Pgn;
use saelient::diagnostic::Command;
use saelient::diagnostic::MemoryAccessRequest;
use saelient::diagnostic::MemoryAccessResponse;
use saelient::diagnostic::Pointer;
use saelient::diagnostic::Status;
use saelient::prelude::*;
use saelient::signal;
use saelient::slot::SaeEC06;
use saelient::slot::SaeEV06;
use saelient::slot::SaePC03;
use saelient::transport::ClearToSend;
use saelient::transport::DataTransfer;
use saelient::transport::EndOfMessageAck;
use saelient::transport::RequestToSend;
use socketcan::{CanFrame, tokio::CanSocket};
use std::time::Duration;
use thiserror::Error;

pub use umi_pdm_messages::pdm20 as messages;

pub type Outputs = crate::Outputs<20>;

#[derive(Error, Debug)]
pub enum Error {
    #[error("io error")]
    Io(#[from] std::io::Error),
    #[error("dbc message error")]
    CanDbc(#[from] ::umi_pdm_messages::pdm20::CanError),
    #[error("socketcan error")]
    CanSocket(#[from] socketcan::Error),
    #[error("j1939 transport protocol error")]
    J1939Transport(String),
    #[error("input parameter out of bounds")]
    ParameterOutOfBounds(String),
}

/// PDM20 interface.
pub struct Pdm20 {
    interface: CanSocket,
    address: u8,
}

impl Pdm20 {
    /// Connect to a PDM20.
    pub fn new(interface: CanSocket, address: u8) -> Self {
        Self { interface, address }
    }

    /// Set a single output on or off.
    pub async fn set_output(&self, output: usize, on: bool) -> Result<(), Error> {
        self.set_outputs_pwm(Outputs::new().ch(output, OutputState::from(on)), 1.0)
            .await
    }

    /// Set a single output with a PWM duty.
    pub async fn set_output_pwm(&self, output: usize, duty: f32) -> Result<(), Error> {
        self.set_outputs_pwm(Outputs::new().ch(output, OutputState::On), duty)
            .await
    }

    /// Set one or more outputs.
    pub async fn set_outputs(&self, outputs: Outputs) -> Result<(), Error> {
        self.set_outputs_pwm(outputs, 1.0).await
    }

    /// Set a number of outputs with a PWM duty.
    ///
    /// `pwm` is clamped to \[0.0, 1.0\].
    pub async fn set_outputs_pwm(&self, outputs: Outputs, pwm_duty: f32) -> Result<(), Error> {
        let duty = (pwm_duty.clamp(0.0, 1.0) * 255.0) as u8;

        let outputs = outputs.as_slice();
        let mut mux = ControlMuxM0::new();
        mux.set_output_1(outputs[0].into())?;
        mux.set_output_2(outputs[1].into())?;
        mux.set_output_3(outputs[2].into())?;
        mux.set_output_4(outputs[3].into())?;
        mux.set_output_5(outputs[4].into())?;
        mux.set_output_6(outputs[5].into())?;
        mux.set_output_7(outputs[6].into())?;
        mux.set_output_8(outputs[7].into())?;
        mux.set_output_9(outputs[8].into())?;
        mux.set_output_10(outputs[9].into())?;
        mux.set_output_11(outputs[10].into())?;
        mux.set_output_12(outputs[11].into())?;
        mux.set_output_13(outputs[12].into())?;
        mux.set_output_14(outputs[13].into())?;
        mux.set_output_15(outputs[14].into())?;
        mux.set_output_16(outputs[15].into())?;
        mux.set_output_17(outputs[16].into())?;
        mux.set_output_18(outputs[17].into())?;
        mux.set_output_19(outputs[18].into())?;
        mux.set_output_20(outputs[19].into())?;
        mux.set_pwm_duty(duty)?;
        let mut frame = Control::new(0)?;
        frame.set_m0(mux)?;

        let id = saelient::Id::builder()
            .da(self.address)
            .sa(0)
            .pgn(pgn::CONTROL)
            .priority(3)
            .build()
            .unwrap();

        self.interface
            .write_frame(CanFrame::new(id, frame.data()).unwrap())
            .await?;

        Ok(())
    }

    /// Restart the PDM.
    pub async fn restart(&self) -> Result<(), Error> {
        let mut mux = ConfigureMuxM0::new();
        mux.set_system_restart(signal::Command::Enable as u8)?;
        let mut frame = Configure::new(0)?;
        frame.set_m0(mux)?;
        let id = saelient::Id::builder()
            .da(self.address)
            .sa(0)
            .pgn(pgn::CONFIGURE)
            .priority(3)
            .build()
            .unwrap();
        self.interface
            .write_frame(CanFrame::new(id, frame.data()).unwrap())
            .await?;
        Ok(())
    }

    /// Reset the PDM configuration.
    ///
    /// A restart is also required for this to take action.
    pub async fn reset(&self) -> Result<(), Error> {
        let mut mux = ConfigureMuxM0::new();
        mux.set_system_reset(signal::Command::Enable as u8)?;
        let mut frame = Configure::new(0)?;
        frame.set_m0(mux)?;
        let id = saelient::Id::builder()
            .da(self.address)
            .sa(0)
            .pgn(pgn::CONFIGURE)
            .priority(3)
            .build()
            .unwrap();
        self.interface
            .write_frame(CanFrame::new(id, frame.data()).unwrap())
            .await?;
        Ok(())
    }

    /// Configure the economisation delay for an output channel.
    ///
    /// `None` will disable economisation on the channel.
    pub async fn output_econ(
        &self,
        output: usize,
        delay: Duration,
        pwm_duty: f32,
    ) -> Result<(), Error> {
        // todo: replace 250 with Param8::MAX
        let delay = (delay.as_millis() / 10).clamp(0, 250) as u8;
        let duty = SaePC03::from_f32(pwm_duty).expect("valid value");

        let mut mux = ConfigureMuxM2::new();
        mux.set_output_channel(output as u8)?;
        mux.set_output_econ_delay(delay)?;
        mux.set_output_econ_duty(duty.parameter().to_raw())?;
        mux.set_output_heartbeat_duration(255)?; // set to j1939 not present value

        let mut frame = Configure::new(2)?;
        frame.set_m2(mux).unwrap();
        let id = saelient::Id::builder()
            .da(self.address)
            .sa(0)
            .pgn(pgn::CONFIGURE)
            .priority(3)
            .build()
            .unwrap();
        self.interface
            .write_frame(CanFrame::new(id, frame.data()).unwrap())
            .await?;
        Ok(())
    }

    /// Disable economisation for an output channel.
    pub async fn output_econ_disable(&self, output: usize) -> Result<(), Error> {
        let mut mux = ConfigureMuxM2::new();
        mux.set_output_channel(output as u8)?;
        mux.set_output_econ_delay(0)?;
        mux.set_output_heartbeat_duration(255)?; // set to j1939 not present value

        let mut frame = Configure::new(2)?;
        frame.set_m2(mux)?;
        let id = saelient::Id::builder()
            .da(self.address)
            .sa(0)
            .pgn(pgn::CONFIGURE)
            .priority(3)
            .build()
            .unwrap();
        self.interface
            .write_frame(CanFrame::new(id, frame.data()).unwrap())
            .await?;
        Ok(())
    }

    /// Configure the heartbeat duration for an output channel.
    pub async fn output_heartbeat(&self, output: usize, duration: Duration) -> Result<(), Error> {
        // todo: replace 250 with Param8::MAX
        let duration = (duration.as_millis() / 100).clamp(0, 250) as u8;

        let mut mux = ConfigureMuxM2::new();
        mux.set_output_channel(output as u8)?;
        mux.set_output_heartbeat_duration(duration)?;
        mux.set_output_econ_delay(255)?; // set to j1939 not present value
        mux.set_output_econ_duty(255)?; // set to j1939 not present value

        let mut frame = Configure::new(2)?;
        frame.set_m2(mux)?;
        let id = saelient::Id::builder()
            .da(self.address)
            .sa(0)
            .pgn(pgn::CONFIGURE)
            .priority(3)
            .build()
            .unwrap();
        self.interface
            .write_frame(CanFrame::new(id, frame.data()).unwrap())
            .await?;
        Ok(())
    }

    /// Disable heartbeat for an output channel.
    pub async fn output_heartbeat_disable(&self, output: usize) -> Result<(), Error> {
        let mut mux = ConfigureMuxM2::new();
        mux.set_output_channel(output as u8).unwrap();
        mux.set_output_heartbeat_duration(0).unwrap();
        mux.set_output_econ_delay(255).unwrap(); // set to j1939 not present value
        mux.set_output_econ_duty(255).unwrap(); // set to j1939 not present value

        let mut frame = Configure::new(2).unwrap();
        frame.set_m2(mux).unwrap();
        let id = saelient::Id::builder()
            .da(self.address)
            .sa(0)
            .pgn(pgn::CONFIGURE)
            .priority(3)
            .build()
            .unwrap();
        self.interface
            .write_frame(CanFrame::new(id, frame.data()).unwrap())
            .await?;
        Ok(())
    }

    /// Read an analog input.
    pub async fn analog_input(&self, input: usize) -> Result<f32, Error> {
        let frame = self.wait_for_message(pgn::ANALOG).await?;

        let analog = AnalogInputs::try_from(frame.data())?;

        let input = match input {
            1 => analog.input_1(),
            2 => analog.input_2(),
            3 => analog.input_3(),
            _ => {
                return Err(Error::ParameterOutOfBounds(
                    "analog input number".to_string(),
                ));
            }
        };

        let reading = saelient::slot::SaeEV06::new(input.into());

        let Some(reading) = reading.as_f32() else {
            return Err(Error::J1939Transport(
                "could not convert parameter to real value".to_string(),
            ));
        };

        Ok(reading)
    }

    /// Get current sense reading for an output.
    pub async fn current_sense(&self, output: usize) -> Result<f32, Error> {
        loop {
            let frame = self.wait_for_message(pgn::OUTPUT_CURRENT).await?;

            let mut sense = CurrentSense::try_from(frame.data())?;

            let value = match (output, sense.mux_multiplexed()?) {
                (1, CurrentSenseMuxIndex::M0(m)) => m.current_sense_1(),
                (2, CurrentSenseMuxIndex::M0(m)) => m.current_sense_2(),
                (3, CurrentSenseMuxIndex::M0(m)) => m.current_sense_3(),
                (4, CurrentSenseMuxIndex::M0(m)) => m.current_sense_4(),
                (5, CurrentSenseMuxIndex::M0(m)) => m.current_sense_5(),
                (6, CurrentSenseMuxIndex::M0(m)) => m.current_sense_6(),
                (7, CurrentSenseMuxIndex::M1(m)) => m.current_sense_7(),
                (8, CurrentSenseMuxIndex::M1(m)) => m.current_sense_8(),
                (9, CurrentSenseMuxIndex::M1(m)) => m.current_sense_9(),
                (10, CurrentSenseMuxIndex::M1(m)) => m.current_sense_10(),
                (11, CurrentSenseMuxIndex::M1(m)) => m.current_sense_11(),
                (12, CurrentSenseMuxIndex::M1(m)) => m.current_sense_12(),
                (13, CurrentSenseMuxIndex::M2(m)) => m.current_sense_13(),
                (14, CurrentSenseMuxIndex::M2(m)) => m.current_sense_14(),
                (15, CurrentSenseMuxIndex::M2(m)) => m.current_sense_15(),
                (16, CurrentSenseMuxIndex::M2(m)) => m.current_sense_16(),
                (17, CurrentSenseMuxIndex::M2(m)) => m.current_sense_17(),
                (18, CurrentSenseMuxIndex::M2(m)) => m.current_sense_18(),
                (19, CurrentSenseMuxIndex::M3(m)) => m.current_sense_19(),
                (20, CurrentSenseMuxIndex::M3(m)) => m.current_sense_20(),
                _ => {
                    return Err(Error::ParameterOutOfBounds("output number".to_string()));
                }
            };

            // todo: handle other values by passing up to the caller.
            if let Some(current) = slot::OutputCurrent::new(value.into()).as_f32() {
                return Ok(current);
            }
        }
    }

    /// Get the bus voltage reading.
    pub async fn bus_voltage(&self) -> Result<f32, Error> {
        let frame = self.wait_for_message(pgn::POWER).await?;

        let power = Power::try_from(frame.data())?;

        let reading = SaeEV06::new(power.bus_voltage().into());

        let Some(reading) = reading.as_f32() else {
            return Err(Error::J1939Transport(
                "could not convert parameter to real value".to_string(),
            ));
        };

        Ok(reading)
    }

    /// Get the bus current reading.
    pub async fn bus_current(&self) -> Result<f32, Error> {
        let frame = self.wait_for_message(pgn::POWER).await?;

        let power = Power::try_from(frame.data())?;

        let reading = SaeEC06::new(power.bus_current().into());

        let Some(reading) = reading.as_f32() else {
            return Err(Error::J1939Transport(
                "could not convert parameter to real value".to_string(),
            ));
        };

        Ok(reading)
    }

    /// Perform the firmware update process.
    pub async fn update_firmware(&self, firmware: &[u8]) -> Result<(), Error> {
        let req_id = saelient::Id::builder()
            .da(self.address)
            .sa(0)
            .pgn(Pgn::MemoryAccessRequest)
            .priority(6)
            .build()
            .unwrap();

        let chunk_size = 1024;
        for (n, chunk) in firmware.chunks(chunk_size).enumerate() {
            // request write
            let offset = n * chunk_size;
            let req = MemoryAccessRequest::new(
                Command::Write,
                Pointer::Direct(offset as u32),
                chunk.len() as u16,
                0,
            );
            log::debug!(
                "Requesting memory access write with offset: {}, length: {}",
                offset,
                chunk.len()
            );
            self.interface
                .write_frame(CanFrame::new(req_id, &<[u8; 8]>::from(&req)).unwrap())
                .await?;

            // get response
            let res = self.wait_for_message(Pgn::MemoryAccessResponse).await?;
            let Ok(res) = MemoryAccessResponse::try_from(res.data()) else {
                return Err(Error::J1939Transport(
                    "could not deserialize frame".to_string(),
                ));
            };
            match res.status() {
                Status::Proceed => {}
                Status::Busy => return Err(Error::J1939Transport("device busy".to_string())),
                status => {
                    return Err(Error::J1939Transport(format!(
                        "memory access request failed: {:?}",
                        status
                    )));
                }
            }

            // write binary data in transfer
            self.transfer(chunk).await?;

            // get memory access complete response
            let res = self.wait_for_message(Pgn::MemoryAccessResponse).await?;
            let Ok(res) = MemoryAccessResponse::try_from(res.data()) else {
                return Err(Error::J1939Transport(
                    "could not deserialize frame".to_string(),
                ));
            };
            match res.status() {
                Status::OperationCompleted => {}
                Status::Busy => return Err(Error::J1939Transport("device busy".to_string())),
                status => {
                    return Err(Error::J1939Transport(format!(
                        "memory access request failed: {:?}",
                        status
                    )));
                }
            }
        }

        log::info!("Firmware load finished. Bootloading...");
        let req = MemoryAccessRequest::new(Command::BootLoad, Pointer::Direct(0), 0, 0);
        self.interface
            .write_frame(CanFrame::new(req_id, &<[u8; 8]>::from(&req)).unwrap())
            .await?;

        Ok(())
    }

    /// Wait for a message with a given PGN that is addressed to us.
    async fn wait_for_message(&self, pgn: Pgn) -> Result<CanFrame, Error> {
        log::debug!("Waiting for response with PGN: {:?}.", pgn);

        loop {
            let frame = self.interface.read_frame().await?;

            let id = match frame.id() {
                Id::Extended(id) => saelient::Id::from(id),
                Id::Standard(_) => continue,
            };

            if let PduFormat::Pdu1(_) = id.pf()
                && id.da() != Some(0)
            {
                continue;
            }

            if id.pgn() == pgn && id.sa() == self.address {
                return Ok(frame);
            }
        }
    }

    /// Do a TP transfer to the PDM.
    async fn transfer(&self, payload: &[u8]) -> Result<(), Error> {
        log::debug!("Starting transfer with length {}.", payload.len());

        // send request-to-send
        let id = saelient::Id::builder()
            .sa(0)
            .da(self.address)
            .pgn(Pgn::TransportProtocolConnectionManagement)
            .build()
            .unwrap();
        let rts = RequestToSend::new(payload.len() as u16, Some(1), Pgn::BinaryDataTransfer);
        let data: [u8; 8] = rts.into();
        self.interface
            .write_frame(CanFrame::new(id, &data).unwrap())
            .await?;

        let res = self
            .wait_for_message(Pgn::TransportProtocolConnectionManagement)
            .await?;
        let Ok(_) = ClearToSend::try_from(res.data()) else {
            return Err(Error::J1939Transport(
                "did not get clear-to-send response".to_string(),
            ));
        };

        let id = saelient::Id::builder()
            .sa(0)
            .da(self.address)
            .pgn(Pgn::TransportProtocolDataTransfer)
            .build()
            .unwrap();
        let mut sequence = 1;

        for chunk in payload.chunks(7) {
            // send data
            let mut data = [0xFF; 7];
            data[..chunk.len()].clone_from_slice(chunk);
            let dt = DataTransfer::new(sequence, data);
            self.interface
                .write_frame(CanFrame::new(id, &<[u8; 8]>::from(&dt)).unwrap())
                .await?;

            // wait for cts response
            let res = self
                .wait_for_message(Pgn::TransportProtocolConnectionManagement)
                .await?;
            let Ok(cts) = ClearToSend::try_from(res.data()) else {
                let Ok(_) = EndOfMessageAck::try_from(res.data()) else {
                    return Err(Error::J1939Transport(
                        "did not get clear-to-send response".to_string(),
                    ));
                };

                return Ok(());
            };
            sequence = cts.next_sequence();
        }

        Err(Error::J1939Transport(
            "did not get final end of message ack".to_string(),
        ))
    }
}
