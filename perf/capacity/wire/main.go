// A loopback-only MQTT 5/QoS 1 fixture. It isolates the receive path from
// general-purpose broker routing. It is not a deployable MQTT broker.
package main

import (
	"bufio"
	"bytes"
	"encoding/binary"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"io"
	"net"
	"os"
	"strconv"
	"sync/atomic"
	"time"
)

const (
	windowPackets = 512
	windowBytes   = 32 * 1024 * 1024
	batchPackets  = 64
)

var subscription = []byte("capacity/#")

type options struct {
	seed, seedSize, topics, size, rate int
	duration                           time.Duration
}

type checkpoint struct {
	Seconds      float64 `json:"seconds"`
	Sent         uint64  `json:"sent"`
	Acknowledged uint64  `json:"acknowledged"`
	Offered      uint64  `json:"offered,omitempty"`
}

type stream struct {
	conn     *net.TCPConn
	received atomic.Uint64
	progress chan struct{}
	failed   chan error
	sent     uint64
}

func main() {
	if err := run(); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}

func run() error {
	var opts options
	sink := flag.Int("sink", 0, "Verify and acknowledge the stream on this loopback port")
	fastSink := flag.Bool("fast-sink", false, "Verify frame headers in receive batches")
	flag.IntVar(&opts.seed, "seed", 2048, "Preloaded concrete topics")
	flag.IntVar(&opts.seedSize, "seed-size", 256, "Payload size on preloaded topics")
	flag.IntVar(&opts.topics, "topics", 32, "Number of concrete topics in the measured traffic")
	flag.IntVar(&opts.size, "size", 32768, "Measured JSON payload size in bytes")
	flag.IntVar(&opts.rate, "rate", 0, "Target messages per second, or zero for maximum pressure")
	flag.DurationVar(&opts.duration, "duration", 8*time.Second, "Duration of the send window")
	flag.Parse()
	if *sink > 0 {
		return receive(*sink, *fastSink)
	}
	if opts.seed < 1 || opts.topics < 1 || opts.seed > 150000 || opts.topics > 150000 ||
		opts.size < 64 || opts.size > 2*1024*1024 || opts.seedSize < 64 || opts.seedSize > 2*1024 || opts.rate < 0 ||
		opts.duration < time.Second || opts.duration > 5*time.Minute {
		return errors.New("invalid benchmark parameters")
	}
	return serve(opts)
}

func serve(opts options) error {
	listener, err := net.ListenTCP("tcp4", &net.TCPAddr{IP: net.IPv4(127, 0, 0, 1)})
	if err != nil {
		return err
	}
	defer listener.Close()
	listener.SetDeadline(time.Now().Add(20 * time.Second))
	emit(map[string]any{"phase": "listening", "port": listener.Addr().(*net.TCPAddr).Port})
	conn, err := listener.AcceptTCP()
	if err != nil {
		return err
	}
	defer conn.Close()
	conn.SetWriteBuffer(512 * 1024)
	conn.SetNoDelay(true)
	conn.SetDeadline(time.Now().Add(20 * time.Second))
	control := bufio.NewReaderSize(conn, 32*1024)
	inflight, err := handshake(conn, control)
	if err != nil {
		return err
	}
	conn.SetDeadline(time.Time{})
	wire := stream{conn: conn, progress: make(chan struct{}, 1), failed: make(chan error, 1)}
	go func() { wire.failed <- wire.readAcknowledgements(control) }()
	warm, err := wire.pump(opts.seed, opts.seedSize, 20000, opts.seed, 15*time.Second, inflight)
	if err != nil {
		return err
	}
	if warm["sent"] != uint64(opts.seed) || warm["acknowledged"] != uint64(opts.seed) {
		return errors.New("warm-up did not settle")
	}
	emit(map[string]any{"phase": "seeded", "sent": opts.seed})
	if _, err := bufio.NewReader(os.Stdin).ReadByte(); err != nil {
		return err
	}

	base := wire.sent
	start := time.Now()
	result, err := wire.pump(opts.topics, opts.size, opts.rate, 0, opts.duration, inflight)
	if err != nil {
		acknowledged := wire.received.Load() - base
		// Include any complete packets from the last write, even on disconnect.
		emit(map[string]any{
			"phase": "disconnected", "error": err.Error(), "sent": wire.sent - base,
			"acknowledged": acknowledged, "elapsedSeconds": time.Since(start).Seconds(),
		})
		return err
	}
	result["phase"] = "finished"
	emit(result)
	_, _ = io.Copy(io.Discard, os.Stdin)
	return nil
}

func handshake(conn *net.TCPConn, reader *bufio.Reader) (int, error) {
	header, body, err := controlFrame(reader)
	if err != nil {
		return 0, err
	}
	if header != 0x10 || len(body) < 11 ||
		!bytes.Equal(body[:7], []byte{0, 4, 'M', 'Q', 'T', 'T', 5}) {
		return 0, errors.New("expected MQTT 5 CONNECT")
	}
	inflight, err := receiveMaximum(body[10:])
	if err != nil {
		return 0, err
	}
	if _, err := conn.Write([]byte{0x20, 3, 0, 0, 0}); err != nil {
		return 0, err
	}
	header, body, err = controlFrame(reader)
	if err != nil {
		return 0, err
	}
	if header != 0x82 || len(body) < 6 || !bytes.Contains(body[2:], subscription) {
		return 0, errors.New("expected SUBSCRIBE for capacity/#")
	}
	_, err = conn.Write([]byte{0x90, 4, body[0], body[1], 0, 1})
	return inflight, err
}

// Read the short list of CONNECT properties emitted by the benchmark clients.
// Reject other CONNECT forms so the fixture never ignores a peer's flow limit.
func receiveMaximum(properties []byte) (int, error) {
	length, width, err := variableInt(properties)
	if err != nil || len(properties) < width+length {
		return 0, errors.New("invalid CONNECT properties")
	}
	props := properties[width : width+length]
	limit := 65535
	for len(props) > 0 {
		var size int
		switch props[0] {
		case 0x11, 0x27:
			size = 5 // session expiry or maximum packet size
		case 0x17, 0x19:
			size = 2 // problem or response information
		case 0x21, 0x22:
			size = 3 // receive maximum or topic alias maximum
		default:
			return 0, fmt.Errorf("unsupported CONNECT property 0x%02x", props[0])
		}
		if len(props) < size {
			return 0, errors.New("truncated CONNECT property")
		}
		if props[0] == 0x21 {
			limit = int(binary.BigEndian.Uint16(props[1:3]))
			if limit == 0 {
				return 0, errors.New("zero receive maximum")
			}
		}
		props = props[size:]
	}
	return limit, nil
}

func (wire *stream) pump(topics, size, rate, count int, duration time.Duration, peerLimit int) (map[string]any, error) {
	window := max(1, min(windowPackets, windowBytes/size, peerLimit))
	batch := batchPackets
	if rate > 0 {
		batch = min(batch, max(1, rate/1000))
	}
	packets := makePacketBatch(topics, size, batch)
	base := wire.sent
	if count == 0 {
		emit(map[string]any{"phase": "started"})
	}
	start := time.Now()
	end := start.Add(duration)
	wire.conn.SetWriteDeadline(end.Add(5 * time.Second))
	var paceTime, waitTime, writeTime time.Duration
	var checkpoints []checkpoint
	nextCheckpoint := start.Add(time.Second)
	for time.Now().Before(end) && (count == 0 || wire.sent-base < uint64(count)) {
		now := time.Now()
		if count == 0 && !now.Before(nextCheckpoint) {
			elapsed := now.Sub(start).Seconds()
			checkpoints = append(checkpoints, checkpoint{
				Seconds: elapsed, Sent: wire.sent - base,
				Acknowledged: wire.received.Load() - base, Offered: uint64(float64(rate) * elapsed),
			})
			nextCheckpoint = start.Add(time.Duration(int(elapsed)+1) * time.Second)
		}
		produced := int(wire.sent - base)
		remaining := batch
		if count > 0 {
			remaining = min(remaining, count-produced)
		}
		if rate > 0 {
			due := int(now.Sub(start).Seconds()*float64(rate)) + 1
			if produced >= due {
				next := start.Add(time.Duration(float64(produced+batch) / float64(rate) * float64(time.Second)))
				time.Sleep(time.Until(minTime(next, end)))
				paceTime += time.Since(now)
				continue
			}
			remaining = min(remaining, due-produced)
		}
		available := window - int(wire.sent-wire.received.Load())
		if available == 0 {
			if err := wire.waitProgress(end); err != nil {
				return nil, err
			}
			waitTime += time.Since(now)
			continue
		}
		sending := min(remaining, available)
		before := time.Now()
		written, err := packets.write(wire.conn, produced, wire.sent, sending)
		wire.sent += uint64(written)
		if err != nil {
			return nil, err
		}
		writeTime += time.Since(before)
	}
	wrote := time.Now()
	acksAtCutoff := wire.received.Load() - base
	drain := wrote.Add(5 * time.Second)
	for wire.received.Load() < wire.sent && time.Now().Before(drain) {
		if err := wire.waitProgress(drain); err != nil {
			return nil, err
		}
	}
	sent := wire.sent - base
	elapsed := wrote.Sub(start).Seconds()
	return map[string]any{
		"sent": sent, "acknowledged": wire.received.Load() - base, "acksAtCutoff": acksAtCutoff,
		"sendWindowSeconds": elapsed, "sentPerSecond": float64(sent) / elapsed,
		"paceSeconds": paceTime.Seconds(), "writeSeconds": writeTime.Seconds(),
		"windowWaitSeconds": waitTime.Seconds(), "inflightPackets": window,
		"checkpoints": checkpoints,
	}, nil
}

// Keep full packets for small, stable topic sets. Larger sets use vectors
// sharing the payload so a high-cardinality fixture stays memory-bounded.
type packetBatch struct {
	headers [][]byte
	payload []byte
	scratch [][64]byte
	vectors net.Buffers
	cycle   []byte
	stride  int
	idIndex int
}

func makePacketBatch(topics, size, batch int) packetBatch {
	payload := jsonPayload(size)
	header := publishHeader(0, size)
	stride := len(header) + size
	count := (batch + topics - 1) / topics * topics
	if topics <= 512 && count <= windowBytes/stride {
		cycle := make([]byte, count*stride)
		for index := 0; index < count; index++ {
			position := index * stride
			copy(cycle[position:], publishHeader(index%topics, size))
			copy(cycle[position+len(header):], payload)
		}
		return packetBatch{cycle: cycle, stride: stride, idIndex: len(header) - 3}
	}
	headers := make([][]byte, topics)
	for index := range headers {
		headers[index] = publishHeader(index, size)
	}
	return packetBatch{
		headers: headers, payload: payload, scratch: make([][64]byte, batch),
		vectors: make(net.Buffers, 2*batch),
	}
}

func (batch *packetBatch) write(conn *net.TCPConn, offset int, firstID uint64, count int) (int, error) {
	if len(batch.cycle) > 0 {
		start := offset % (len(batch.cycle) / batch.stride) * batch.stride
		count = min(count, (len(batch.cycle)-start)/batch.stride)
		for index := 0; index < count; index++ {
			id := start + index*batch.stride + batch.idIndex
			binary.BigEndian.PutUint16(batch.cycle[id:], packetID(firstID+uint64(index)))
		}
		written, err := conn.Write(batch.cycle[start : start+count*batch.stride])
		return written / batch.stride, err
	}
	for index := 0; index < count; index++ {
		header := batch.headers[(offset+index)%len(batch.headers)]
		data := batch.scratch[index][:len(header)]
		copy(data, header)
		binary.BigEndian.PutUint16(data[len(data)-3:], packetID(firstID+uint64(index)))
		batch.vectors[2*index] = data
		batch.vectors[2*index+1] = batch.payload
	}
	span := batch.vectors[:2*count]
	written, err := span.WriteTo(conn)
	if err != nil {
		count = 0
		for written > 0 {
			header := batch.headers[(offset+count)%len(batch.headers)]
			written -= int64(len(header) + len(batch.payload))
			if written >= 0 {
				count++
			}
		}
	}
	return count, err
}

func (wire *stream) waitProgress(deadline time.Time) error {
	// Most acknowledgements are already pending when the send loop reaches
	// the window limit. Avoid allocating a timer in that common path.
	select {
	case err := <-wire.failed:
		return err
	case <-wire.progress:
		return nil
	default:
	}
	timer := time.NewTimer(time.Until(deadline))
	defer timer.Stop()
	select {
	case err := <-wire.failed:
		return err
	case <-wire.progress:
	case <-timer.C:
	}
	return nil
}

func (wire *stream) readAcknowledgements(reader *bufio.Reader) error {
	var ack [2]byte
	for {
		header, length, err := packetHeader(reader)
		if err != nil {
			return err
		}
		switch {
		case header == 0x40 && length >= 2 && length <= 128:
			if _, err := io.ReadFull(reader, ack[:]); err != nil {
				return err
			}
			if binary.BigEndian.Uint16(ack[:]) != packetID(wire.received.Load()) {
				return errors.New("unexpected PUBACK sequence")
			}
			if length > 2 {
				reason, err := reader.ReadByte()
				if err != nil || reason != 0 {
					return fmt.Errorf("PUBACK did not report success: %d (%v)", reason, err)
				}
				if _, err := reader.Discard(length - 3); err != nil {
					return err
				}
			}
			wire.received.Add(1)
			select {
			case wire.progress <- struct{}{}:
			default:
			}
		case header == 0xc0 && length == 0:
			if _, err := wire.conn.Write([]byte{0xd0, 0}); err != nil {
				return err
			}
		default:
			return fmt.Errorf("unexpected packet 0x%02x, %d bytes", header, length)
		}
	}
}

func receive(port int, fast bool) error {
	conn, err := net.DialTCP("tcp4", nil, &net.TCPAddr{IP: net.IPv4(127, 0, 0, 1), Port: port})
	if err != nil {
		return err
	}
	defer conn.Close()
	conn.SetNoDelay(true)
	conn.SetReadBuffer(512 * 1024)
	reader := bufio.NewReaderSize(conn, 256*1024)
	hello := []byte{0x10, 0x16, 0, 4, 'M', 'Q', 'T', 'T', 5, 2, 0, 0, 0, 0, 9}
	hello = append(hello, []byte("wire-sink")...)
	if _, err := conn.Write(hello); err != nil {
		return err
	}
	if header, body, err := controlFrame(reader); err != nil || header != 0x20 || len(body) < 2 || body[1] != 0 {
		return fmt.Errorf("expected successful CONNACK: %v", err)
	}
	subscribe := []byte{0x82, byte(6 + len(subscription)), 0, 1, 0, 0, byte(len(subscription))}
	subscribe = append(subscribe, subscription...)
	subscribe = append(subscribe, 1)
	if _, err := conn.Write(subscribe); err != nil {
		return err
	}
	if header, body, err := controlFrame(reader); err != nil || header != 0x90 || len(body) < 4 || body[3] != 1 {
		return fmt.Errorf("expected successful SUBACK: %v", err)
	}
	if fast {
		return receiveBatches(reader, conn)
	}
	writer := bufio.NewWriterSize(conn, 1024)
	var (
		topicLength [2]byte
		topic       [64]byte
		id          [3]byte
		reply       = [4]byte{0x40, 2, 0, 0}
		sequence    uint64
	)
	for {
		header, length, err := packetHeader(reader)
		if err == io.EOF {
			return nil
		}
		if err != nil {
			return err
		}
		if header != 0x32 || length < 5 || length > 2*1024*1024+64 {
			return errors.New("invalid PUBLISH in reference receiver")
		}
		if _, err := io.ReadFull(reader, topicLength[:]); err != nil {
			return err
		}
		topicBytes := int(binary.BigEndian.Uint16(topicLength[:]))
		if topicBytes == 0 || topicBytes > len(topic) || topicBytes+5 >= length {
			return errors.New("invalid topic length")
		}
		if _, err := io.ReadFull(reader, topic[:topicBytes]); err != nil {
			return err
		}
		if !bytes.HasPrefix(topic[:topicBytes], []byte("capacity/live/device-")) {
			return errors.New("unexpected topic prefix")
		}
		if _, err := io.ReadFull(reader, id[:]); err != nil {
			return err
		}
		if id[2] != 0 || binary.BigEndian.Uint16(id[:2]) != packetID(sequence) {
			return errors.New("unexpected PUBLISH sequence or properties")
		}
		if _, err := reader.Discard(length - topicBytes - 5); err != nil {
			return err
		}
		copy(reply[2:], id[:2])
		if _, err := writer.Write(reply[:]); err != nil {
			return err
		}
		sequence++
		if writer.Buffered() >= 64 || reader.Buffered() == 0 {
			if err := writer.Flush(); err != nil {
				return err
			}
		}
	}
}

func controlFrame(reader *bufio.Reader) (byte, []byte, error) {
	header, length, err := packetHeader(reader)
	if err != nil {
		return 0, nil, err
	}
	if length > 4096 {
		return 0, nil, errors.New("oversized control packet")
	}
	body := make([]byte, length)
	_, err = io.ReadFull(reader, body)
	return header, body, err
}

func packetHeader(reader *bufio.Reader) (byte, int, error) {
	header, err := reader.ReadByte()
	if err != nil {
		return 0, 0, err
	}
	var encoded [4]byte
	for index := range encoded {
		part, err := reader.ReadByte()
		if err != nil {
			return 0, 0, err
		}
		encoded[index] = part
		if part < 128 {
			length, _, err := variableInt(encoded[:index+1])
			return header, length, err
		}
	}
	return 0, 0, errors.New("invalid packet length")
}

func variableInt(encoded []byte) (int, int, error) {
	value := 0
	for index, part := range encoded {
		if index == 4 {
			break
		}
		value += int(part&127) << (7 * index)
		if part < 128 {
			return value, index + 1, nil
		}
	}
	return 0, 0, errors.New("invalid MQTT variable integer")
}

func publishHeader(topicIndex, size int) []byte {
	topic := fmt.Sprintf("capacity/live/device-%05d", topicIndex)
	remaining := len(topic) + 5 + size
	header := []byte{0x32}
	// MQTT variable integers have the same continuation encoding as Uvarint.
	header = binary.AppendUvarint(header, uint64(remaining))
	header = binary.BigEndian.AppendUint16(header, uint16(len(topic)))
	header = append(header, topic...)
	return append(header, 0, 0, 0)
}

func jsonPayload(size int) []byte {
	payload := bytes.Repeat([]byte{'x'}, size)
	copy(payload, []byte(`{"value":21.5,"reading":"`))
	copy(payload[size-2:], []byte(`"}`))
	return payload
}

func packetID(sequence uint64) uint16 { return uint16(sequence%65535 + 1) }

func minTime(first, second time.Time) time.Time {
	if first.Before(second) {
		return first
	}
	return second
}

func emit(data map[string]any) {
	if err := json.NewEncoder(os.Stdout).Encode(data); err != nil {
		panic(strconv.Quote(err.Error()))
	}
}
